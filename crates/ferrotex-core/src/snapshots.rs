use crate::db::ProjectRepository;
use crate::diff::compute_file_diff;
use crate::error::CoreError;
use crate::models::{FileDiff, SnapshotDiffResponse, SnapshotFileRecord, SnapshotSummary};
use crate::path_safety::sanitize_rel_path;
use crate::storage::ProjectStorage;
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub struct SnapshotService;

impl SnapshotService {
    async fn read_workspace_files(
        storage: &ProjectStorage,
        project_id: &str,
    ) -> Result<(Vec<SnapshotFileRecord>, String), CoreError> {
        let entries = storage.list_files(project_id).await?;
        let mut records = Vec::new();
        let mut hasher = Sha256::new();

        for entry in entries {
            if entry.is_dir {
                continue;
            }
            let bytes = storage.read_raw_file(project_id, &entry.path).await?;
            hasher.update(entry.path.as_bytes());
            hasher.update([0u8]);
            hasher.update(&bytes);
            hasher.update([0u8]);

            let (is_binary, content_text, content_blob) = if entry.is_binary {
                (true, None, Some(bytes.clone()))
            } else {
                match String::from_utf8(bytes.clone()) {
                    Ok(txt) => (false, Some(txt), None),
                    Err(_) => (true, None, Some(bytes.clone())),
                }
            };

            records.push(SnapshotFileRecord {
                path: entry.path,
                content_text,
                content_blob,
                is_binary,
                size: bytes.len() as u64,
            });
        }

        let content_hash = hex::encode(hasher.finalize());
        Ok((records, content_hash))
    }

    pub async fn capture_snapshot(
        repo: &ProjectRepository,
        storage: &ProjectStorage,
        project_id: &str,
        author_id: &str,
        author_name: &str,
        label: Option<&str>,
        is_auto: bool,
    ) -> Result<Option<SnapshotSummary>, CoreError> {
        let (files, content_hash) = Self::read_workspace_files(storage, project_id).await?;

        if is_auto {
            if let Some((latest_hash, latest_auto, latest_time)) =
                repo.latest_snapshot_meta(project_id).await?
            {
                if latest_hash == content_hash {
                    return Ok(None);
                }
                if latest_auto && (Utc::now() - latest_time) < Duration::minutes(5) {
                    return Ok(None);
                }
            }
        }

        let summary = repo
            .create_snapshot(
                project_id,
                author_id,
                author_name,
                label.map(str::trim).filter(|s| !s.is_empty()),
                is_auto,
                &content_hash,
                &files,
            )
            .await?;

        Ok(Some(summary))
    }

    pub async fn diff_snapshot(
        repo: &ProjectRepository,
        storage: &ProjectStorage,
        project_id: &str,
        snapshot_id: &str,
        against: Option<&str>,
    ) -> Result<SnapshotDiffResponse, CoreError> {
        let snap = repo.get_snapshot(project_id, snapshot_id).await?;
        let snap_files = repo.get_snapshot_files(snapshot_id).await?;
        let old_map: BTreeMap<String, SnapshotFileRecord> =
            snap_files.into_iter().map(|f| (f.path.clone(), f)).collect();

        let (to_label, new_map): (String, BTreeMap<String, SnapshotFileRecord>) = match against {
            None | Some("current") | Some("") => {
                let (curr, _) = Self::read_workspace_files(storage, project_id).await?;
                (
                    "Current workspace".to_string(),
                    curr.into_iter().map(|f| (f.path.clone(), f)).collect(),
                )
            }
            Some(other_id) => {
                let other = repo.get_snapshot(project_id, other_id).await?;
                let other_files = repo.get_snapshot_files(other_id).await?;
                let lbl = other
                    .label
                    .clone()
                    .unwrap_or_else(|| other.created_at.format("%Y-%m-%d %H:%M").to_string());
                (
                    lbl,
                    other_files.into_iter().map(|f| (f.path.clone(), f)).collect(),
                )
            }
        };

        let all_paths: BTreeSet<String> = old_map
            .keys()
            .chain(new_map.keys())
            .cloned()
            .collect();

        let mut diffs: Vec<FileDiff> = Vec::new();
        for path in all_paths {
            let old_f = old_map.get(&path);
            let new_f = new_map.get(&path);
            let is_binary = old_f.is_some_and(|f| f.is_binary) || new_f.is_some_and(|f| f.is_binary);

            if is_binary {
                let same = match (old_f, new_f) {
                    (Some(a), Some(b)) => a.content_blob == b.content_blob && a.size == b.size,
                    _ => false,
                };
                if !same {
                    diffs.push(FileDiff {
                        path,
                        status: match (old_f.is_some(), new_f.is_some()) {
                            (false, true) => "added".into(),
                            (true, false) => "removed".into(),
                            _ => "modified".into(),
                        },
                        is_binary: true,
                        additions: 0,
                        deletions: 0,
                        hunks: Vec::new(),
                    });
                }
                continue;
            }

            let d = compute_file_diff(
                &path,
                old_f.and_then(|f| f.content_text.as_deref()),
                new_f.and_then(|f| f.content_text.as_deref()),
                false,
            );
            if d.status != "unchanged" {
                diffs.push(d);
            }
        }

        let from_label = snap
            .label
            .unwrap_or_else(|| snap.created_at.format("%Y-%m-%d %H:%M").to_string());

        Ok(SnapshotDiffResponse {
            from_label,
            to_label,
            files: diffs,
        })
    }

    /// Restores either a single file (`only_path`) or the entire workspace from `snapshot_id`.
    /// Captures a safety snapshot `"Before restore"` first.
    /// Returns updated text files `(path, Some(text))` and deleted paths `(path, None)`.
    pub async fn restore_snapshot(
        repo: &ProjectRepository,
        storage: &ProjectStorage,
        project_id: &str,
        snapshot_id: &str,
        author_id: &str,
        author_name: &str,
        only_path: Option<&str>,
    ) -> Result<Vec<(String, Option<String>)>, CoreError> {
        let _snap = repo.get_snapshot(project_id, snapshot_id).await?;
        let snap_files = repo.get_snapshot_files(snapshot_id).await?;

        // Always take a safety snapshot before overwriting workspace files.
        let _ = Self::capture_snapshot(
            repo,
            storage,
            project_id,
            author_id,
            author_name,
            Some("Before restore"),
            false,
        )
        .await?;

        let mut changes: Vec<(String, Option<String>)> = Vec::new();

        if let Some(target_rel) = only_path {
            let clean = crate::path_safety::normalize_display_path(&sanitize_rel_path(target_rel)?);
            let record = snap_files
                .into_iter()
                .find(|f| f.path == clean)
                .ok_or_else(|| CoreError::NotFound(format!("file {clean} not in snapshot")))?;
            if record.is_binary {
                let bytes = record.content_blob.unwrap_or_default();
                storage.write_binary_file(project_id, &clean, &bytes).await?;
            } else {
                let text = record.content_text.unwrap_or_default();
                storage.write_text_file(project_id, &clean, &text).await?;
                changes.push((clean, Some(text)));
            }
        } else {
            let snap_paths: BTreeSet<String> = snap_files.iter().map(|f| f.path.clone()).collect();
            let existing = storage.list_files(project_id).await?;

            // Remove files not present in the snapshot.
            for entry in existing {
                if !entry.is_dir && !snap_paths.contains(&entry.path) {
                    let _ = storage.delete_path(project_id, &entry.path).await;
                    changes.push((entry.path, None));
                }
            }

            // Write snapshot files back into src/.
            for record in snap_files {
                if record.is_binary {
                    let bytes = record.content_blob.unwrap_or_default();
                    storage
                        .write_binary_file(project_id, &record.path, &bytes)
                        .await?;
                } else {
                    let text = record.content_text.unwrap_or_default();
                    storage
                        .write_text_file(project_id, &record.path, &text)
                        .await?;
                    changes.push((record.path, Some(text)));
                }
            }
        }

        repo.touch_project(project_id).await?;
        Ok(changes)
    }
}
