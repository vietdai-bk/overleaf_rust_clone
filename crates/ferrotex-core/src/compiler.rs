use crate::error::CoreError;
use crate::log_parser::parse_latex_log;
use crate::models::{CompileResult, CompilerEngine, ToolchainStatus};
use crate::path_safety::{clean_canonical_path, sanitize_rel_path};
use async_trait::async_trait;
use chrono::Utc;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::process::Command;

const DEFAULT_TIMEOUT_SECS: u64 = 60;
const DEFAULT_TECTONIC_TIMEOUT_SECS: u64 = 600;

fn tectonic_timeout() -> Duration {
    let secs = std::env::var("FERROTEX_TECTONIC_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|s| s.max(30))
        .unwrap_or(DEFAULT_TECTONIC_TIMEOUT_SECS);
    Duration::from_secs(secs)
}

/// Clears everything inside `abs_build` except the `.crdt/` snapshot directory.
async fn clean_build_dir_preserving_crdt(abs_build: &Path) -> Result<(), CoreError> {
    let mut entries = tokio::fs::read_dir(abs_build).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name();
        if name == ".crdt" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = tokio::fs::remove_dir_all(path).await;
        } else {
            let _ = tokio::fs::remove_file(path).await;
        }
    }
    Ok(())
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn configure_hidden_command(cmd: &mut Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

fn find_on_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    #[cfg(windows)]
    let candidates: Vec<String> = {
        let lower = bin.to_ascii_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".cmd") || lower.ends_with(".bat") {
            vec![bin.to_string()]
        } else {
            vec![
                format!("{bin}.exe"),
                format!("{bin}.cmd"),
                format!("{bin}.bat"),
                bin.to_string(),
            ]
        }
    };
    #[cfg(not(windows))]
    let candidates = vec![bin.to_string()];

    for dir in std::env::split_paths(&path_var) {
        for cand in &candidates {
            let full = dir.join(cand);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

/// Resolves a portable `tectonic` binary in order:
/// 1. `FERROTEX_TECTONIC_BIN` environment variable
/// 2. Sibling `tectonic` (`tectonic.exe` on Windows) next to the current executable
/// 3. `tectonic` on `PATH`
pub fn resolve_tectonic_bin() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("FERROTEX_TECTONIC_BIN") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.is_file() {
                return Some(path);
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            #[cfg(windows)]
            let names = ["tectonic.exe", "tectonic"];
            #[cfg(not(windows))]
            let names = ["tectonic"];
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    find_on_path("tectonic")
}

/// Mirrors subdirectories from `abs_src` into `abs_build` so TeX `\include{subdir/file}`
/// commands can write `build/subdir/file.aux` without failing.
async fn mirror_src_subdirs(abs_src: &Path, abs_build: &Path) -> Result<(), CoreError> {
    let src = abs_src.to_path_buf();
    let build = abs_build.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
        for entry in walkdir::WalkDir::new(&src)
            .min_depth(1)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.file_name() != ".git")
        {
            let entry = entry.map_err(|e| CoreError::Other(e.to_string()))?;
            if entry.file_type().is_dir() {
                if let Ok(rel) = entry.path().strip_prefix(&src) {
                    let target = build.join(rel);
                    std::fs::create_dir_all(target)?;
                }
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| CoreError::Other(e.to_string()))??;
    Ok(())
}

fn command_exists(bin: &str) -> bool {
    find_on_path(bin).is_some()
}

pub fn detect_toolchain() -> ToolchainStatus {
    ToolchainStatus {
        pdflatex: command_exists("pdflatex"),
        xelatex: command_exists("xelatex"),
        lualatex: command_exists("lualatex"),
        latexmk: command_exists("latexmk"),
        synctex: command_exists("synctex"),
        docker: command_exists("docker"),
        tectonic: resolve_tectonic_bin().is_some(),
    }
}

#[async_trait]
pub trait CompileBackend: Send + Sync {
    async fn compile(
        &self,
        src_dir: &Path,
        build_dir: &Path,
        main_file: &str,
        engine: CompilerEngine,
        clean: bool,
    ) -> Result<CompileResult, CoreError>;
}

#[derive(Debug, Clone)]
pub struct LocalTeXLiveBackend {
    timeout: Duration,
}

impl Default for LocalTeXLiveBackend {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        }
    }
}

impl LocalTeXLiveBackend {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    async fn run_clean(&self, abs_src: &Path, abs_build: &Path, main_file: &str) -> Result<(), CoreError> {
        let mut cmd = Command::new("latexmk");
        configure_hidden_command(&mut cmd);
        cmd.current_dir(abs_src)
            .arg("-norc")
            .arg("-C")
            .arg(format!("-outdir={}", abs_build.to_string_lossy()))
            .arg(main_file)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let _ = tokio::time::timeout(Duration::from_secs(15), cmd.status()).await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn compile_with_tectonic(
        &self,
        abs_src: &Path,
        abs_build: &Path,
        rel_main: &Path,
        main_arg: &str,
        clean: bool,
        tectonic_bin: &Path,
        fallback_note: Option<String>,
    ) -> Result<CompileResult, CoreError> {
        if clean {
            clean_build_dir_preserving_crdt(abs_build).await?;
        }
        mirror_src_subdirs(abs_src, abs_build).await?;

        let pdf_path = abs_build.join(rel_main.with_extension("pdf"));
        let log_path = abs_build.join(rel_main.with_extension("log"));

        let timeout = tectonic_timeout();
        let started = Instant::now();
        let mut cmd = Command::new(tectonic_bin);
        configure_hidden_command(&mut cmd);
        cmd.current_dir(abs_src)
            .arg("--color")
            .arg("never")
            .arg("--outdir")
            .arg(abs_build)
            .arg("--synctex")
            .arg("--keep-logs")
            .arg("--untrusted")
            .arg(main_arg)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = match tokio::time::timeout(timeout, cmd.output()).await {
            Ok(res) => res?,
            Err(_) => {
                return Err(CoreError::CompileTimeout(timeout.as_secs()));
            }
        };

        let duration_ms = started.elapsed().as_millis() as u64;
        let exit_code = output.status.code();
        let success = output.status.success();
        let pdf_ready = pdf_path.exists();

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut raw_log = if log_path.exists() {
            match tokio::fs::read(&log_path).await {
                Ok(bytes) => {
                    let mut text = String::from_utf8_lossy(&bytes).into_owned();
                    if !success && !stderr.trim().is_empty() {
                        text.push_str("\n--- Tectonic stderr ---\n");
                        text.push_str(&stderr);
                    }
                    text
                }
                Err(_) => format!("{stdout}\n{stderr}"),
            }
        } else {
            format!("{stdout}\n{stderr}")
        };

        if let Some(note) = fallback_note {
            raw_log = format!("{note}\n{raw_log}");
        }

        let diagnostics = parse_latex_log(&raw_log, abs_src);

        Ok(CompileResult {
            success,
            exit_code,
            duration_ms,
            pdf_ready,
            diagnostics,
            raw_log,
            compiled_at: Utc::now(),
        })
    }
}

#[async_trait]
impl CompileBackend for LocalTeXLiveBackend {
    async fn compile(
        &self,
        src_dir: &Path,
        build_dir: &Path,
        main_file: &str,
        engine: CompilerEngine,
        clean: bool,
    ) -> Result<CompileResult, CoreError> {
        let rel_main = sanitize_rel_path(main_file)?;
        let abs_main = src_dir.join(&rel_main);
        if !abs_main.exists() {
            return Err(CoreError::NotFound(format!("main file not found: {main_file}")));
        }

        tokio::fs::create_dir_all(build_dir).await?;
        let abs_src = clean_canonical_path(tokio::fs::canonicalize(src_dir).await?);
        let abs_build = clean_canonical_path(tokio::fs::canonicalize(build_dir).await?);
        let main_arg = rel_main.to_string_lossy().replace('\\', "/");

        if engine == CompilerEngine::Tectonic {
            let tectonic_bin = resolve_tectonic_bin().ok_or_else(|| {
                CoreError::Other(
                    "Tectonic compiler binary not found. Set FERROTEX_TECTONIC_BIN or install tectonic."
                        .to_string(),
                )
            })?;
            return self
                .compile_with_tectonic(
                    &abs_src,
                    &abs_build,
                    &rel_main,
                    &main_arg,
                    clean,
                    &tectonic_bin,
                    None,
                )
                .await;
        }

        if !command_exists("latexmk") || !command_exists(engine.as_str()) {
            if let Some(tectonic_bin) = resolve_tectonic_bin() {
                let note = format!(
                    "[FerroTeX] Host TeX Live ({}/latexmk) not found; falling back to bundled Tectonic ({}).",
                    engine.as_str(),
                    tectonic_bin.display()
                );
                return self
                    .compile_with_tectonic(
                        &abs_src,
                        &abs_build,
                        &rel_main,
                        &main_arg,
                        clean,
                        &tectonic_bin,
                        Some(note),
                    )
                    .await;
            }
        }

        if clean {
            self.run_clean(&abs_src, &abs_build, &main_arg).await?;
        }
        mirror_src_subdirs(&abs_src, &abs_build).await?;

        let pdf_path = abs_build.join(rel_main.with_extension("pdf"));
        let log_path = abs_build.join(rel_main.with_extension("log"));

        let started = Instant::now();
        let mut cmd = Command::new("latexmk");
        configure_hidden_command(&mut cmd);
        cmd.current_dir(&abs_src)
            .arg("-norc")
            .arg("-quiet")
            .arg(format!("-outdir={}", abs_build.to_string_lossy()))
            .arg("-synctex=1")
            .arg("-interaction=nonstopmode")
            .arg("-file-line-error")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if !pdf_path.exists() {
            cmd.arg("-g");
        }

        match engine {
            CompilerEngine::PdfLatex => {
                cmd.arg("-pdf").arg(
                    "-pdflatex=pdflatex -interaction=nonstopmode -file-line-error -synctex=1 -no-shell-escape %O %S",
                );
            }
            CompilerEngine::XeLatex | CompilerEngine::Tectonic => {
                cmd.arg("-xelatex").arg(
                    "-xelatex=xelatex -interaction=nonstopmode -file-line-error -synctex=1 -no-shell-escape %O %S",
                );
            }
            CompilerEngine::LuaLatex => {
                cmd.arg("-lualatex").arg(
                    "-lualatex=lualatex -interaction=nonstopmode -file-line-error -synctex=1 -no-shell-escape %O %S",
                );
            }
        }

        cmd.arg(&main_arg);

        let output = match tokio::time::timeout(self.timeout, cmd.output()).await {
            Ok(res) => res?,
            Err(_) => {
                return Err(CoreError::CompileTimeout(self.timeout.as_secs()));
            }
        };

        let duration_ms = started.elapsed().as_millis() as u64;
        let exit_code = output.status.code();
        let success = output.status.success();

        let pdf_ready = pdf_path.exists();

        let raw_log = if log_path.exists() {
            match tokio::fs::read(&log_path).await {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(_) => format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                ),
            }
        } else {
            format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        };

        let diagnostics = parse_latex_log(&raw_log, &abs_src);

        Ok(CompileResult {
            success,
            exit_code,
            duration_ms,
            pdf_ready,
            diagnostics,
            raw_log,
            compiled_at: Utc::now(),
        })
    }
}

pub const DOCKER_SRC_MOUNT: &str = "/workspace/src";
pub const DOCKER_BUILD_MOUNT: &str = "/workspace/build";

#[derive(Debug, Clone)]
pub struct DockerSandboxConfig {
    pub image: String,
    pub timeout: Duration,
    pub memory_limit: String,
    pub cpus: String,
    pub pids_limit: u32,
}

impl Default for DockerSandboxConfig {
    fn default() -> Self {
        Self {
            image: "ferrotex-texlive:latest".to_string(),
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
            memory_limit: "1g".to_string(),
            cpus: "2.0".to_string(),
            pids_limit: 128,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DockerSandboxBackend {
    config: DockerSandboxConfig,
}

impl DockerSandboxBackend {
    pub fn new(config: DockerSandboxConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &DockerSandboxConfig {
        &self.config
    }

    pub fn build_docker_args(
        &self,
        abs_src: &Path,
        abs_build: &Path,
        main_arg: &str,
        engine: CompilerEngine,
        force_rebuild: bool,
        uid_gid: Option<(u32, u32)>,
    ) -> Vec<String> {
        let mut args = vec![
            "run".to_string(),
            "--rm".to_string(),
            "--network=none".to_string(),
            "--cap-drop=ALL".to_string(),
            "--security-opt=no-new-privileges".to_string(),
            format!("--memory={}", self.config.memory_limit),
            format!("--cpus={}", self.config.cpus),
            format!("--pids-limit={}", self.config.pids_limit),
        ];

        if let Some((uid, gid)) = uid_gid {
            args.push("-u".to_string());
            args.push(format!("{uid}:{gid}"));
        }

        args.extend([
            "-v".to_string(),
            format!("{}:{DOCKER_SRC_MOUNT}:ro", abs_src.to_string_lossy()),
            "-v".to_string(),
            format!("{}:{DOCKER_BUILD_MOUNT}:rw", abs_build.to_string_lossy()),
            "-w".to_string(),
            DOCKER_SRC_MOUNT.to_string(),
            self.config.image.clone(),
            "latexmk".to_string(),
            "-norc".to_string(),
            "-quiet".to_string(),
            format!("-outdir={DOCKER_BUILD_MOUNT}"),
            "-synctex=1".to_string(),
            "-interaction=nonstopmode".to_string(),
            "-file-line-error".to_string(),
        ]);

        if force_rebuild {
            args.push("-g".to_string());
        }

        match engine {
            CompilerEngine::PdfLatex => {
                args.push("-pdf".to_string());
                args.push("-pdflatex=pdflatex -interaction=nonstopmode -file-line-error -synctex=1 -no-shell-escape %O %S".to_string());
            }
            CompilerEngine::XeLatex | CompilerEngine::Tectonic => {
                args.push("-xelatex".to_string());
                args.push("-xelatex=xelatex -interaction=nonstopmode -file-line-error -synctex=1 -no-shell-escape %O %S".to_string());
            }
            CompilerEngine::LuaLatex => {
                args.push("-lualatex".to_string());
                args.push("-lualatex=lualatex -interaction=nonstopmode -file-line-error -synctex=1 -no-shell-escape %O %S".to_string());
            }
        }

        args.push(main_arg.to_string());
        args
    }

    pub fn normalize_container_log(raw_log: &str) -> String {
        raw_log.replace(&format!("{DOCKER_SRC_MOUNT}/"), "./")
    }

    async fn clean_build_dir(abs_build: &Path) -> Result<(), CoreError> {
        clean_build_dir_preserving_crdt(abs_build).await
    }
}

#[async_trait]
impl CompileBackend for DockerSandboxBackend {
    async fn compile(
        &self,
        src_dir: &Path,
        build_dir: &Path,
        main_file: &str,
        engine: CompilerEngine,
        clean: bool,
    ) -> Result<CompileResult, CoreError> {
        let rel_main = sanitize_rel_path(main_file)?;
        let abs_main = src_dir.join(&rel_main);
        if !abs_main.exists() {
            return Err(CoreError::NotFound(format!("main file not found: {main_file}")));
        }

        tokio::fs::create_dir_all(build_dir).await?;
        let abs_src = clean_canonical_path(tokio::fs::canonicalize(src_dir).await?);
        let abs_build = clean_canonical_path(tokio::fs::canonicalize(build_dir).await?);
        let main_arg = rel_main.to_string_lossy().replace('\\', "/");

        if clean {
            Self::clean_build_dir(&abs_build).await?;
        }
        mirror_src_subdirs(&abs_src, &abs_build).await?;

        let pdf_path = abs_build.join(rel_main.with_extension("pdf"));
        let log_path = abs_build.join(rel_main.with_extension("log"));
        let force_rebuild = !pdf_path.exists();

        #[cfg(unix)]
        let uid_gid = {
            use std::os::unix::fs::MetadataExt;
            abs_src.metadata().ok().map(|m| (m.uid(), m.gid()))
        };
        #[cfg(not(unix))]
        let uid_gid = None;

        let args = self.build_docker_args(
            &abs_src,
            &abs_build,
            &main_arg,
            engine,
            force_rebuild,
            uid_gid,
        );

        let started = Instant::now();
        let mut cmd = Command::new("docker");
        configure_hidden_command(&mut cmd);
        cmd.args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let output = match tokio::time::timeout(self.config.timeout, cmd.output()).await {
            Ok(res) => res?,
            Err(_) => {
                return Err(CoreError::CompileTimeout(self.config.timeout.as_secs()));
            }
        };

        let duration_ms = started.elapsed().as_millis() as u64;
        let exit_code = output.status.code();
        let success = output.status.success();
        let pdf_ready = pdf_path.exists();

        let raw_log_unnormalized = if log_path.exists() {
            match tokio::fs::read(&log_path).await {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(_) => format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                ),
            }
        } else {
            format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        };

        let raw_log = Self::normalize_container_log(&raw_log_unnormalized);
        let diagnostics = parse_latex_log(&raw_log, &abs_src);

        Ok(CompileResult {
            success,
            exit_code,
            duration_ms,
            pdf_ready,
            diagnostics,
            raw_log,
            compiled_at: Utc::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_args_are_hardened_and_respect_engine() {
        let backend = DockerSandboxBackend::default();
        let args = backend.build_docker_args(
            Path::new("/srv/proj/src"),
            Path::new("/srv/proj/build"),
            "main.tex",
            CompilerEngine::XeLatex,
            true,
            Some((1000, 1000)),
        );

        assert!(args.contains(&"--network=none".to_string()));
        assert!(args.contains(&"--cap-drop=ALL".to_string()));
        assert!(args.contains(&"--security-opt=no-new-privileges".to_string()));
        assert!(args.contains(&"/srv/proj/src:/workspace/src:ro".to_string()));
        assert!(args.contains(&"/srv/proj/build:/workspace/build:rw".to_string()));
        assert!(args.contains(&"1000:1000".to_string()));
        assert!(args.contains(&"-g".to_string()));
        assert!(args.contains(&"-xelatex".to_string()));
        assert!(args.iter().any(|a| a.contains("-no-shell-escape")));
        assert_eq!(args.last().map(String::as_str), Some("main.tex"));
    }

    #[test]
    fn normalizes_container_log_paths() {
        let raw = "/workspace/src/sections/intro.tex:12: Undefined control sequence.\n";
        let normalized = DockerSandboxBackend::normalize_container_log(raw);
        let diags = parse_latex_log(&normalized, Path::new("/srv/proj/src"));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].file, "sections/intro.tex");
        assert_eq!(diags[0].line, Some(12));
    }

    #[test]
    fn default_tectonic_timeout_is_600_seconds() {
        assert_eq!(DEFAULT_TECTONIC_TIMEOUT_SECS, 600);
        if std::env::var("FERROTEX_TECTONIC_TIMEOUT_SECS").is_err() {
            assert_eq!(tectonic_timeout(), Duration::from_secs(600));
        }
    }
}
