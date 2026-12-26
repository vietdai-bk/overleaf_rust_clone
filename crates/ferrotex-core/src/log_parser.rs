use crate::models::{Diagnostic, DiagnosticSeverity};
use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

const MAX_DIAGNOSTICS: usize = 200;

fn normalize_log_file_path(raw: &str, project_src_dir: &Path) -> String {
    let trimmed = raw.trim().trim_matches('"').replace('\\', "/");
    let src_str = project_src_dir
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string();

    let stripped = if let Some(rest) = trimmed.strip_prefix(&format!("{src_str}/")) {
        rest
    } else if let Ok(canon) = project_src_dir.canonicalize() {
        let canon_str = canon
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_string();
        if let Some(rest) = trimmed.strip_prefix(&format!("{canon_str}/")) {
            rest
        } else {
            &trimmed
        }
    } else {
        &trimmed
    };

    let stripped = stripped.strip_prefix("./").unwrap_or(stripped);
    stripped.to_string()
}

fn is_likely_project_file(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    if path.starts_with("/usr/") || path.starts_with("/var/") || path.starts_with("/opt/") {
        return false;
    }
    true
}

fn missing_package_hint(msg: &str) -> Option<String> {
    static MISSING_FILE_RE: OnceLock<Regex> = OnceLock::new();
    let re = MISSING_FILE_RE.get_or_init(|| Regex::new(r"File `([^']+)' not found").unwrap());
    let file = re.captures(msg)?.get(1)?.as_str();
    let hint = match file {
        "algorithm.sty" | "algpseudocode.sty" | "algorithmic.sty" | "algorithm2e.sty" => {
            "Install on Ubuntu/Debian: sudo apt install texlive-science"
        }
        "lualatex-math.sty" | "luatexbase.sty" => {
            "Install on Ubuntu/Debian: sudo apt install texlive-luatex (or switch compiler to XeLaTeX)"
        }
        "IEEEtran.cls" | "acmart.cls" | "llncs.cls" => {
            "Install on Ubuntu/Debian: sudo apt install texlive-publishers"
        }
        "tikz.sty" | "pgfplots.sty" => {
            "Install on Ubuntu/Debian: sudo apt install texlive-pictures"
        }
        "tcolorbox.sty" | "fontawesome5.sty" => {
            "Install on Ubuntu/Debian: sudo apt install texlive-latex-extra"
        }
        "lmodern.sty" => "Install on Ubuntu/Debian: sudo apt install lmodern",
        other if other.ends_with(".sty") || other.ends_with(".cls") => {
            "Missing TeX package — install via apt (e.g. texlive-latex-extra / texlive-science / texlive-full) or switch to Docker sandbox."
        }
        _ => return None,
    };
    Some(hint.to_string())
}

pub fn parse_latex_log(raw_log: &str, project_src_dir: &Path) -> Vec<Diagnostic> {
    static FILE_LINE_ERR_RE: OnceLock<Regex> = OnceLock::new();
    static CLASSIC_ERR_RE: OnceLock<Regex> = OnceLock::new();
    static LINE_NUM_RE: OnceLock<Regex> = OnceLock::new();
    static WARN_RE: OnceLock<Regex> = OnceLock::new();
    static INPUT_LINE_RE: OnceLock<Regex> = OnceLock::new();
    static BOX_WARN_RE: OnceLock<Regex> = OnceLock::new();
    static BOX_LINES_RE: OnceLock<Regex> = OnceLock::new();
    static TEX_FILE_PUSH_RE: OnceLock<Regex> = OnceLock::new();

    let file_line_err_re = FILE_LINE_ERR_RE
        .get_or_init(|| Regex::new(r"^(\./[^\s:]+|[^\s:]+\.(?:tex|sty|cls|bib|bbl|aux|inc)):(\d+):\s*(.+)$").unwrap());
    let classic_err_re = CLASSIC_ERR_RE.get_or_init(|| Regex::new(r"^!\s+(.+)$").unwrap());
    let line_num_re = LINE_NUM_RE.get_or_init(|| Regex::new(r"^l\.(\d+)\s*(.*)$").unwrap());
    let warn_re = WARN_RE.get_or_init(|| {
        Regex::new(r"^(?:LaTeX|Package\s+[\w.-]+|Class\s+[\w.-]+|pdfTeX|XeTeX|LuaTeX)\s+Warning:\s*(.+)$").unwrap()
    });
    let input_line_re = INPUT_LINE_RE.get_or_init(|| Regex::new(r"on input line (\d+)").unwrap());
    let box_warn_re = BOX_WARN_RE
        .get_or_init(|| Regex::new(r"^(Overfull|Underfull)\s+\\[hv]box\s+(.+)$").unwrap());
    let box_lines_re = BOX_LINES_RE.get_or_init(|| Regex::new(r"at lines? (\d+)").unwrap());
    let tex_file_push_re =
        TEX_FILE_PUSH_RE.get_or_init(|| Regex::new(r"\((\./[^\s()]+\.(?:tex|bib))").unwrap());

    let lines: Vec<&str> = raw_log.lines().collect();
    let mut diagnostics = Vec::new();
    let mut seen: HashSet<(u8, String, Option<u32>, String)> = HashSet::new();
    let mut current_file = "main.tex".to_string();

    let push_diag = |diags: &mut Vec<Diagnostic>,
                     seen: &mut HashSet<(u8, String, Option<u32>, String)>,
                     severity: DiagnosticSeverity,
                     file: String,
                     line: Option<u32>,
                     message: String,
                     context: Option<String>| {
        if diags.len() >= MAX_DIAGNOSTICS {
            return;
        }
        let sev_key = match severity {
            DiagnosticSeverity::Error => 0,
            DiagnosticSeverity::Warning => 1,
            DiagnosticSeverity::Info => 2,
        };
        let msg = message.trim().to_string();
        if msg.is_empty() {
            return;
        }
        let key = (sev_key, file.clone(), line, msg.clone());
        if seen.insert(key) {
            let final_context = context
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .or_else(|| missing_package_hint(&msg));
            diags.push(Diagnostic {
                severity,
                file,
                line,
                message: msg,
                context: final_context,
            });
        }
    };

    let mut i = 0;
    while i < lines.len() && diagnostics.len() < MAX_DIAGNOSTICS {
        let line = lines[i].trim_end();

        // Track active project .tex/.bib file heuristically from TeX's `(\./foo.tex` log markers.
        for cap in tex_file_push_re.captures_iter(line) {
            let candidate = normalize_log_file_path(&cap[1], project_src_dir);
            if is_likely_project_file(&candidate) {
                current_file = candidate;
            }
        }

        // 1. -file-line-error style: ./main.tex:42: Undefined control sequence.
        if let Some(cap) = file_line_err_re.captures(line) {
            let file = normalize_log_file_path(&cap[1], project_src_dir);
            let line_no = cap[2].parse::<u32>().ok();
            let msg = cap[3].to_string();
            let mut context = None;
            if i + 1 < lines.len() {
                let next = lines[i + 1].trim();
                if !next.is_empty() && !next.starts_with('!') && !file_line_err_re.is_match(next) {
                    context = Some(next.to_string());
                }
            }
            if is_likely_project_file(&file) {
                current_file = file.clone();
            }
            push_diag(
                &mut diagnostics,
                &mut seen,
                DiagnosticSeverity::Error,
                file,
                line_no,
                msg,
                context,
            );
            i += 1;
            continue;
        }

        // 2. Classic TeX error style: ! Undefined control sequence. followed by l.12 ...
        if let Some(cap) = classic_err_re.captures(line) {
            let msg = cap[1].to_string();
            if msg.starts_with("==> Fatal error") {
                i += 1;
                continue;
            }
            let mut line_no = None;
            let mut context = None;
            let lookahead_end = (i + 6).min(lines.len());
            for next_line in &lines[(i + 1)..lookahead_end] {
                if let Some(lcap) = line_num_re.captures(next_line.trim_end()) {
                    line_no = lcap[1].parse::<u32>().ok();
                    context = Some(lcap[2].trim().to_string());
                    break;
                }
            }
            // Avoid duplicating an immediately preceding file-line-error with same message/line.
            let dup_msg_match = diagnostics.last().is_some_and(|d| {
                d.severity == DiagnosticSeverity::Error
                    && d.line == line_no
                    && (d.message.contains(&msg) || msg.contains(&d.message))
            });
            if !dup_msg_match {
                push_diag(
                    &mut diagnostics,
                    &mut seen,
                    DiagnosticSeverity::Error,
                    current_file.clone(),
                    line_no,
                    msg,
                    context,
                );
            }
            i += 1;
            continue;
        }

        // 3. LaTeX / Package / Class warnings (may wrap across 1-2 continuation lines).
        if let Some(cap) = warn_re.captures(line) {
            let mut msg = cap[1].trim().to_string();
            let mut j = i + 1;
            while j < lines.len() && j < i + 4 {
                let cont = lines[j];
                if cont.starts_with('(') && cont.contains(')') {
                    let stripped = cont
                        .trim_start()
                        .split_once(')')
                        .map(|(_, rest)| rest.trim())
                        .unwrap_or("");
                    if !stripped.is_empty() {
                        msg.push(' ');
                        msg.push_str(stripped);
                        j += 1;
                        continue;
                    }
                }
                break;
            }
            let line_no = input_line_re
                .captures(&msg)
                .and_then(|c| c[1].parse::<u32>().ok());
            push_diag(
                &mut diagnostics,
                &mut seen,
                DiagnosticSeverity::Warning,
                current_file.clone(),
                line_no,
                msg,
                None,
            );
            i = j;
            continue;
        }

        // 4. Overfull / Underfull \hbox / \vbox warnings.
        if box_warn_re.is_match(line) {
            let line_no = box_lines_re
                .captures(line)
                .and_then(|c| c[1].parse::<u32>().ok());
            push_diag(
                &mut diagnostics,
                &mut seen,
                DiagnosticSeverity::Info,
                current_file.clone(),
                line_no,
                line.to_string(),
                None,
            );
            i += 1;
            continue;
        }

        i += 1;
    }

    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_line_error_and_classic_and_warnings() {
        let log = r#"
This is pdfTeX, Version 3.141592653
(./main.tex
(./sections/intro.tex
./sections/intro.tex:14: Undefined control sequence.
l.14 \badcmd
            {hello}
LaTeX Warning: Reference `fig:missing' on page 1 undefined on input line 21.
Package hyperref Warning: Token not allowed in a PDF string on input line 8.
Overfull \hbox (12.3pt too wide) in paragraph at lines 30--35
! Missing $ inserted.
<inserted text>
                $
l.42 a_b
"#;
        let diags = parse_latex_log(log, Path::new("/tmp/project/src"));

        assert!(diags.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error
                && d.file == "sections/intro.tex"
                && d.line == Some(14)
                && d.message.contains("Undefined control sequence")
        }));

        assert!(diags.iter().any(|d| {
            d.severity == DiagnosticSeverity::Warning
                && d.line == Some(21)
                && d.message.contains("Reference `fig:missing'")
        }));

        assert!(diags.iter().any(|d| {
            d.severity == DiagnosticSeverity::Warning
                && d.line == Some(8)
                && d.message.contains("Token not allowed")
        }));

        assert!(diags.iter().any(|d| {
            d.severity == DiagnosticSeverity::Info
                && d.line == Some(30)
                && d.message.contains("Overfull \\hbox")
        }));

        assert!(diags.iter().any(|d| {
            d.severity == DiagnosticSeverity::Error
                && d.line == Some(42)
                && d.message.contains("Missing $ inserted")
        }));
    }

    #[test]
    fn strips_absolute_src_prefix() {
        let log = "/tmp/myproj/src/chapters/one.tex:9: Emergency stop.\n";
        let diags = parse_latex_log(log, Path::new("/tmp/myproj/src"));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].file, "chapters/one.tex");
        assert_eq!(diags[0].line, Some(9));
    }

    #[test]
    fn adds_hint_for_missing_algorithm_package() {
        let log = "! LaTeX Error: File `algorithm.sty' not found.\n";
        let diags = parse_latex_log(log, Path::new("/tmp/myproj/src"));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Error);
        assert!(
            diags[0]
                .context
                .as_deref()
                .is_some_and(|c| c.contains("texlive-science")),
            "expected texlive-science hint, got: {:?}",
            diags[0].context
        );
    }
}
