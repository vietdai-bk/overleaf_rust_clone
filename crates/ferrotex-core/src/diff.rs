use crate::models::{DiffHunk, DiffLine, DiffLineKind, FileDiff};
use similar::{ChangeTag, TextDiff};

pub fn compute_file_diff(
    path: &str,
    old_text: Option<&str>,
    new_text: Option<&str>,
    is_binary: bool,
) -> FileDiff {
    if is_binary {
        let status = match (old_text.is_some(), new_text.is_some()) {
            (false, true) => "added",
            (true, false) => "removed",
            _ => "modified",
        };
        return FileDiff {
            path: path.to_string(),
            status: status.to_string(),
            is_binary: true,
            additions: 0,
            deletions: 0,
            hunks: Vec::new(),
        };
    }

    let status = match (old_text, new_text) {
        (None, Some(_)) => "added",
        (Some(_), None) => "removed",
        (Some(a), Some(b)) if a == b => "unchanged",
        (None, None) => "unchanged",
        _ => "modified",
    };

    let old_s = old_text.unwrap_or("");
    let new_s = new_text.unwrap_or("");
    let diff = TextDiff::from_lines(old_s, new_s);

    let mut additions = 0usize;
    let mut deletions = 0usize;
    let mut hunks = Vec::new();

    for group in diff.grouped_ops(3) {
        let mut lines = Vec::new();
        let old_start = group
            .first()
            .map(|op| op.old_range().start + 1)
            .unwrap_or(1);
        let new_start = group
            .first()
            .map(|op| op.new_range().start + 1)
            .unwrap_or(1);

        for op in group {
            for change in diff.iter_changes(&op) {
                let kind = match change.tag() {
                    ChangeTag::Delete => {
                        deletions += 1;
                        DiffLineKind::Del
                    }
                    ChangeTag::Insert => {
                        additions += 1;
                        DiffLineKind::Add
                    }
                    ChangeTag::Equal => DiffLineKind::Context,
                };
                let text = change.to_string_lossy().trim_end_matches('\n').to_string();
                lines.push(DiffLine {
                    kind,
                    old_line: change.old_index().map(|i| i + 1),
                    new_line: change.new_index().map(|i| i + 1),
                    text,
                });
            }
        }

        if !lines.is_empty() {
            hunks.push(DiffHunk {
                old_start,
                new_start,
                lines,
            });
        }
    }

    FileDiff {
        path: path.to_string(),
        status: status.to_string(),
        is_binary: false,
        additions,
        deletions,
        hunks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_modified_added_removed_diffs() {
        let modified = compute_file_diff(
            "main.tex",
            Some("line1\nold\nline3\n"),
            Some("line1\nnew\nline3\nextra\n"),
            false,
        );
        assert_eq!(modified.status, "modified");
        assert_eq!(modified.additions, 2);
        assert_eq!(modified.deletions, 1);
        assert_eq!(modified.hunks.len(), 1);

        let added = compute_file_diff("new.tex", None, Some("hello\n"), false);
        assert_eq!(added.status, "added");
        assert_eq!(added.additions, 1);

        let removed = compute_file_diff("old.tex", Some("bye\n"), None, false);
        assert_eq!(removed.status, "removed");
        assert_eq!(removed.deletions, 1);

        let unchanged = compute_file_diff("same.tex", Some("a\n"), Some("a\n"), false);
        assert_eq!(unchanged.status, "unchanged");
        assert!(unchanged.hunks.is_empty());
    }
}
