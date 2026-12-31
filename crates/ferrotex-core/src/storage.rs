use crate::error::CoreError;
use crate::models::FileEntry;
use crate::path_safety::{normalize_display_path, resolve_within, sanitize_rel_path};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tiff", "tif", "pdf", "eps", "ps", "dvi",
    "ttf", "otf", "woff", "woff2", "zip", "gz", "tar", "7z", "mp3", "mp4", "wav",
];

#[derive(Clone, Debug)]
pub struct ProjectStorage {
    data_dir: PathBuf,
    custom_src_dirs: Arc<RwLock<HashMap<String, PathBuf>>>,
}

impl ProjectStorage {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            custom_src_dirs: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn set_custom_src_dir(&self, project_id: &str, dir: Option<PathBuf>) {
        if let Ok(mut map) = self.custom_src_dirs.write() {
            match dir {
                Some(path) => {
                    map.insert(project_id.to_string(), path);
                }
                None => {
                    map.remove(project_id);
                }
            }
        }
    }

    pub fn custom_src_dir(&self, project_id: &str) -> Option<PathBuf> {
        self.custom_src_dirs
            .read()
            .ok()
            .and_then(|map| map.get(project_id).cloned())
    }

    pub fn project_root(&self, project_id: &str) -> PathBuf {
        self.data_dir.join("projects").join(project_id)
    }

    pub fn src_dir(&self, project_id: &str) -> PathBuf {
        if let Some(custom) = self.custom_src_dir(project_id) {
            custom
        } else {
            self.project_root(project_id).join("src")
        }
    }

    pub fn build_dir(&self, project_id: &str) -> PathBuf {
        self.project_root(project_id).join("build")
    }

    pub fn pdf_path(&self, project_id: &str, main_file: &str) -> Result<PathBuf, CoreError> {
        let rel = sanitize_rel_path(main_file)?;
        let stem_rel = rel.with_extension("pdf");
        Ok(self.build_dir(project_id).join(stem_rel))
    }

    pub fn log_path(&self, project_id: &str, main_file: &str) -> Result<PathBuf, CoreError> {
        let rel = sanitize_rel_path(main_file)?;
        let stem_rel = rel.with_extension("log");
        Ok(self.build_dir(project_id).join(stem_rel))
    }

    pub async fn init_project_dir(&self, project_id: &str) -> Result<(), CoreError> {
        tokio::fs::create_dir_all(self.src_dir(project_id)).await?;
        tokio::fs::create_dir_all(self.build_dir(project_id)).await?;
        Ok(())
    }

    pub async fn delete_project_dir(&self, project_id: &str) -> Result<(), CoreError> {
        // Never delete external user-selected source directories; only unregister them
        // and remove FerroTeX's internal project directory (build artifacts, default src).
        self.set_custom_src_dir(project_id, None);
        let root = self.project_root(project_id);
        if root.exists() {
            tokio::fs::remove_dir_all(root).await?;
        }
        Ok(())
    }

    /// Copies all non-`.git` files and subdirectories from `from_dir` into `to_dir`
    /// without overwriting files that already exist in `to_dir`.
    pub async fn copy_src_contents(from_dir: &Path, to_dir: &Path) -> Result<usize, CoreError> {
        let src = from_dir.to_path_buf();
        let dst = to_dir.to_path_buf();
        tokio::task::spawn_blocking(move || -> Result<usize, CoreError> {
            std::fs::create_dir_all(&dst)?;
            let mut copied = 0usize;
            for entry in WalkDir::new(&src)
                .min_depth(1)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| e.file_name() != ".git")
            {
                let entry = entry.map_err(|e| CoreError::Other(e.to_string()))?;
                let abs = entry.path();
                let Ok(rel) = abs.strip_prefix(&src) else {
                    continue;
                };
                let target = dst.join(rel);
                if entry.file_type().is_dir() {
                    std::fs::create_dir_all(&target)?;
                } else if !target.exists() {
                    if let Some(parent) = target.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::copy(abs, &target)?;
                    copied += 1;
                }
            }
            Ok(copied)
        })
        .await
        .map_err(|e| CoreError::Other(e.to_string()))?
    }

    pub fn is_binary_extension(path: &Path) -> bool {
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| BINARY_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
            .unwrap_or(false)
    }

    pub async fn list_files(&self, project_id: &str) -> Result<Vec<FileEntry>, CoreError> {
        let src = self.src_dir(project_id);
        if !src.exists() {
            return Ok(Vec::new());
        }

        let entries = tokio::task::spawn_blocking(move || -> Result<Vec<FileEntry>, CoreError> {
            let mut list = Vec::new();
            for entry in WalkDir::new(&src)
                .min_depth(1)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| e.file_name() != ".git")
            {
                let entry = entry.map_err(|e| CoreError::Other(e.to_string()))?;
                let abs = entry.path();
                let Ok(rel) = abs.strip_prefix(&src) else {
                    continue;
                };
                let display_path = normalize_display_path(rel);
                if display_path.is_empty() {
                    continue;
                }
                let meta = entry
                    .metadata()
                    .map_err(|e| CoreError::Other(e.to_string()))?;
                let is_dir = meta.is_dir();
                let is_binary = !is_dir && Self::is_binary_extension(abs);
                let modified_at = meta.modified().ok().map(DateTime::<Utc>::from);
                let name = abs
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| display_path.clone());

                list.push(FileEntry {
                    path: display_path,
                    name,
                    is_dir,
                    size: if is_dir { 0 } else { meta.len() },
                    is_binary,
                    modified_at,
                });
            }

            list.sort_by(|a, b| {
                // Sort hierarchically: compare parent directories first, directories before files.
                let a_parts: Vec<&str> = a.path.split('/').collect();
                let b_parts: Vec<&str> = b.path.split('/').collect();
                let min_len = a_parts.len().min(b_parts.len());
                for i in 0..min_len {
                    if a_parts[i] != b_parts[i] {
                        let a_is_dir = i + 1 < a_parts.len() || a.is_dir;
                        let b_is_dir = i + 1 < b_parts.len() || b.is_dir;
                        return match (a_is_dir, b_is_dir) {
                            (true, false) => std::cmp::Ordering::Less,
                            (false, true) => std::cmp::Ordering::Greater,
                            _ => a_parts[i]
                                .to_ascii_lowercase()
                                .cmp(&b_parts[i].to_ascii_lowercase())
                                .then_with(|| a_parts[i].cmp(b_parts[i])),
                        };
                    }
                }
                a_parts.len().cmp(&b_parts.len())
            });

            Ok(list)
        })
        .await
        .map_err(|e| CoreError::Other(e.to_string()))??;

        Ok(entries)
    }

    pub async fn read_raw_file(&self, project_id: &str, rel: &str) -> Result<Vec<u8>, CoreError> {
        let src = self.src_dir(project_id);
        let full = resolve_within(&src, rel)?;
        if !full.exists() || full.is_dir() {
            return Err(CoreError::NotFound(rel.to_string()));
        }
        Ok(tokio::fs::read(full).await?)
    }

    pub async fn read_text_file(&self, project_id: &str, rel: &str) -> Result<(String, bool), CoreError> {
        let src = self.src_dir(project_id);
        let full = resolve_within(&src, rel)?;
        if !full.exists() || full.is_dir() {
            return Err(CoreError::NotFound(rel.to_string()));
        }
        if Self::is_binary_extension(&full) {
            return Ok((String::new(), true));
        }
        let bytes = tokio::fs::read(full).await?;
        match String::from_utf8(bytes) {
            Ok(text) => Ok((text, false)),
            Err(_) => Ok((String::new(), true)),
        }
    }

    pub async fn write_text_file(
        &self,
        project_id: &str,
        rel: &str,
        content: &str,
    ) -> Result<String, CoreError> {
        let src = self.src_dir(project_id);
        let full = resolve_within(&src, rel)?;
        if let Some(parent) = full.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&full, content.as_bytes()).await?;
        Ok(normalize_display_path(&sanitize_rel_path(rel)?))
    }

    pub async fn write_binary_file(
        &self,
        project_id: &str,
        rel: &str,
        bytes: &[u8],
    ) -> Result<String, CoreError> {
        let src = self.src_dir(project_id);
        let full = resolve_within(&src, rel)?;
        if let Some(parent) = full.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&full, bytes).await?;
        Ok(normalize_display_path(&sanitize_rel_path(rel)?))
    }

    pub async fn create_dir(&self, project_id: &str, rel: &str) -> Result<String, CoreError> {
        let src = self.src_dir(project_id);
        let full = resolve_within(&src, rel)?;
        tokio::fs::create_dir_all(&full).await?;
        Ok(normalize_display_path(&sanitize_rel_path(rel)?))
    }

    pub async fn rename_path(
        &self,
        project_id: &str,
        from_rel: &str,
        to_rel: &str,
    ) -> Result<String, CoreError> {
        let src = self.src_dir(project_id);
        let from_norm = normalize_display_path(&sanitize_rel_path(from_rel)?);
        let to_norm = normalize_display_path(&sanitize_rel_path(to_rel)?);
        if from_norm == to_norm {
            return Ok(to_norm);
        }
        let from = resolve_within(&src, &from_norm)?;
        let to = resolve_within(&src, &to_norm)?;
        if !from.exists() {
            return Err(CoreError::NotFound(from_rel.to_string()));
        }
        if from.is_dir() && to_norm.starts_with(&format!("{from_norm}/")) {
            return Err(CoreError::BadRequest(format!(
                "cannot move folder '{from_norm}' into itself"
            )));
        }
        if to.exists() {
            return Err(CoreError::AlreadyExists(to_rel.to_string()));
        }
        if let Some(parent) = to.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::rename(&from, &to).await?;
        Ok(to_norm)
    }

    pub async fn delete_path(&self, project_id: &str, rel: &str) -> Result<(), CoreError> {
        let src = self.src_dir(project_id);
        let full = resolve_within(&src, rel)?;
        if !full.exists() {
            return Err(CoreError::NotFound(rel.to_string()));
        }
        if full.is_dir() {
            tokio::fs::remove_dir_all(&full).await?;
        } else {
            tokio::fs::remove_file(&full).await?;
        }
        Ok(())
    }

    pub async fn export_zip_bytes(&self, project_id: &str) -> Result<Vec<u8>, CoreError> {
        let src = self.src_dir(project_id);
        tokio::task::spawn_blocking(move || -> Result<Vec<u8>, CoreError> {
            let mut buf = Cursor::new(Vec::new());
            {
                let mut zip = ZipWriter::new(&mut buf);
                let options = SimpleFileOptions::default()
                    .compression_method(CompressionMethod::Deflated)
                    .unix_permissions(0o644);

                for entry in WalkDir::new(&src)
                    .min_depth(1)
                    .follow_links(false)
                    .into_iter()
                    .filter_entry(|e| e.file_name() != ".git")
                {
                    let entry = entry.map_err(|e| CoreError::Other(e.to_string()))?;
                    let abs = entry.path();
                    let Ok(rel) = abs.strip_prefix(&src) else {
                        continue;
                    };
                    let name = normalize_display_path(rel);
                    if name.is_empty() {
                        continue;
                    }
                    if entry.file_type().is_dir() {
                        zip.add_directory(format!("{name}/"), options)
                            .map_err(|e| CoreError::Other(e.to_string()))?;
                    } else {
                        zip.start_file(&name, options)
                            .map_err(|e| CoreError::Other(e.to_string()))?;
                        let data = std::fs::read(abs)?;
                        zip.write_all(&data)?;
                    }
                }
                zip.finish().map_err(|e| CoreError::Other(e.to_string()))?;
            }
            Ok(buf.into_inner())
        })
        .await
        .map_err(|e| CoreError::Other(e.to_string()))?
    }
}
