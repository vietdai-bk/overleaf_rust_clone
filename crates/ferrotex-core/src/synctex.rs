use crate::error::CoreError;
use crate::models::{SyncTexForwardTarget, SyncTexInverseResult};
use crate::path_safety::{clean_canonical_path, normalize_display_path, sanitize_rel_path};
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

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

pub struct SyncTexService;

impl SyncTexService {
    pub async fn forward(
        src_dir: &Path,
        build_dir: &Path,
        main_file: &str,
        rel_file: &str,
        line: u32,
        column: u32,
    ) -> Result<Vec<SyncTexForwardTarget>, CoreError> {
        let rel_main = sanitize_rel_path(main_file)?;
        let rel_target = sanitize_rel_path(rel_file)?;
        let abs_src = clean_canonical_path(tokio::fs::canonicalize(src_dir).await?);
        let abs_build = clean_canonical_path(tokio::fs::canonicalize(build_dir).await?);
        let pdf_path = abs_build.join(rel_main.with_extension("pdf"));
        if !pdf_path.exists() {
            return Err(CoreError::NotFound("compiled PDF not found".into()));
        }

        let abs_input = abs_src.join(&rel_target);
        let canon_input = abs_input
            .canonicalize()
            .map(clean_canonical_path)
            .unwrap_or_else(|_| abs_input.clone());
        let rel_slash = normalize_display_path(&rel_target);

        let candidates = [
            canon_input.to_string_lossy().into_owned(),
            format!("./{rel_slash}"),
            rel_slash.clone(),
            format!("/workspace/src/{rel_slash}"),
            format!("/workspace/src/./{rel_slash}"),
        ];

        for candidate in &candidates {
            let input_spec = format!("{line}:{column}:{candidate}");
            let mut cmd = Command::new("synctex");
            configure_hidden_command(&mut cmd);
            let output = cmd
                .current_dir(&abs_src)
                .arg("view")
                .arg("-i")
                .arg(&input_spec)
                .arg("-o")
                .arg(&pdf_path)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .output()
                .await?;

            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let targets = parse_forward_output(&stdout);
                if !targets.is_empty() {
                    return Ok(targets);
                }
            }
        }

        Ok(Vec::new())
    }

    pub async fn inverse(
        src_dir: &Path,
        build_dir: &Path,
        main_file: &str,
        page: u32,
        x: f64,
        y: f64,
    ) -> Result<Option<SyncTexInverseResult>, CoreError> {
        let rel_main = sanitize_rel_path(main_file)?;
        let abs_src = clean_canonical_path(tokio::fs::canonicalize(src_dir).await?);
        let abs_build = clean_canonical_path(tokio::fs::canonicalize(build_dir).await?);
        let pdf_path = abs_build.join(rel_main.with_extension("pdf"));
        if !pdf_path.exists() {
            return Err(CoreError::NotFound("compiled PDF not found".into()));
        }

        let spec = format!("{page}:{x:.2}:{y:.2}:{}", pdf_path.to_string_lossy());
        let mut cmd = Command::new("synctex");
        configure_hidden_command(&mut cmd);
        let output = cmd
            .current_dir(&abs_src)
            .arg("edit")
            .arg("-o")
            .arg(&spec)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .output()
            .await?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CoreError::SyncTexFailed(stderr.trim().to_string()));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(parse_inverse_output(&stdout, &abs_src))
    }
}

pub fn parse_forward_output(stdout: &str) -> Vec<SyncTexForwardTarget> {
    let mut results = Vec::new();
    let mut in_block = false;
    let mut page: Option<u32> = None;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut h = 0.0_f64;
    let mut v = 0.0_f64;
    let mut width = 0.0_f64;
    let mut height = 0.0_f64;

    for raw in stdout.lines() {
        let line = raw.trim();
        if line == "SyncTeX result begin" {
            in_block = true;
            continue;
        }
        if line == "SyncTeX result end" {
            if let Some(p) = page {
                results.push(SyncTexForwardTarget {
                    page: p,
                    x,
                    y,
                    h,
                    v,
                    width,
                    height,
                });
            }
            break;
        }
        if !in_block {
            continue;
        }
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim();
        match key {
            "Page" => {
                // If a second record starts with Page:, flush the previous one.
                if let Some(p) = page.take() {
                    results.push(SyncTexForwardTarget {
                        page: p,
                        x,
                        y,
                        h,
                        v,
                        width,
                        height,
                    });
                    x = 0.0;
                    y = 0.0;
                    h = 0.0;
                    v = 0.0;
                    width = 0.0;
                    height = 0.0;
                }
                page = val.parse::<u32>().ok();
            }
            "x" => x = val.parse::<f64>().unwrap_or(0.0),
            "y" => y = val.parse::<f64>().unwrap_or(0.0),
            "h" => h = val.parse::<f64>().unwrap_or(0.0),
            "v" => v = val.parse::<f64>().unwrap_or(0.0),
            "W" => width = val.parse::<f64>().unwrap_or(0.0),
            "H" => height = val.parse::<f64>().unwrap_or(0.0),
            _ => {}
        }
    }

    results
}

pub fn parse_inverse_output(stdout: &str, src_dir: &Path) -> Option<SyncTexInverseResult> {
    let mut in_block = false;
    let mut input: Option<String> = None;
    let mut line_no: Option<u32> = None;
    let mut column: i32 = -1;

    for raw in stdout.lines() {
        let line = raw.trim();
        if line == "SyncTeX result begin" {
            in_block = true;
            continue;
        }
        if line == "SyncTeX result end" {
            break;
        }
        if !in_block {
            continue;
        }
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim();
        match key {
            "Input" => {
                if input.is_none() {
                    input = Some(val.to_string());
                }
            }
            "Line" => {
                if line_no.is_none() {
                    line_no = val.parse::<u32>().ok();
                }
            }
            "Column" if column == -1 => {
                column = val.parse::<i32>().unwrap_or(-1);
            }
            _ => {}
        }
    }

    let raw_input = input?;
    let line = line_no?;
    let input_path = Path::new(&raw_input);

    let rel_file = if let Ok(rel) = input_path.strip_prefix(src_dir) {
        normalize_display_path(rel)
    } else if let Ok(rel) = input_path.strip_prefix("/workspace/src") {
        normalize_display_path(rel)
    } else if let (Ok(canon_src), Ok(canon_in)) = (src_dir.canonicalize(), input_path.canonicalize())
    {
        if let Ok(rel) = canon_in.strip_prefix(&canon_src) {
            normalize_display_path(rel)
        } else {
            return None;
        }
    } else if input_path.is_relative() {
        normalize_display_path(input_path)
    } else {
        return None;
    };

    if rel_file.is_empty() {
        return None;
    }

    Some(SyncTexInverseResult {
        file: rel_file,
        line,
        column,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_forward_output_blocks() {
        let stdout = r#"
This is SyncTeX command line utility, version 1.5
SyncTeX result begin
Output:main.pdf
Page:2
x:72.000000
y:140.500000
h:72.000000
v:142.000000
W:468.000000
H:12.000000
before:
offset:0
middle:
after:
Page:2
x:72.000000
y:156.000000
h:72.000000
v:158.000000
W:420.000000
H:12.000000
SyncTeX result end
"#;
        let targets = parse_forward_output(stdout);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].page, 2);
        assert!((targets[0].width - 468.0).abs() < 0.01);
        assert!((targets[1].v - 158.0).abs() < 0.01);
    }

    #[test]
    fn parses_inverse_output_relative_to_src() {
        let stdout = r#"
SyncTeX result begin
Output:/tmp/p/build/main.pdf
Input:/tmp/p/src/./sections/intro.tex
Line:19
Column:-1
Offset:0
Context:
SyncTeX result end
"#;
        let res = parse_inverse_output(stdout, Path::new("/tmp/p/src")).unwrap();
        assert_eq!(res.file, "sections/intro.tex");
        assert_eq!(res.line, 19);
    }

    #[test]
    fn parses_inverse_output_from_docker_mount() {
        let stdout = r#"
SyncTeX result begin
Output:/workspace/build/main.pdf
Input:/workspace/src/./sections/intro.tex
Line:7
Column:2
Offset:0
Context:
SyncTeX result end
"#;
        let res = parse_inverse_output(stdout, Path::new("/host/project/src")).unwrap();
        assert_eq!(res.file, "sections/intro.tex");
        assert_eq!(res.line, 7);
    }
}
