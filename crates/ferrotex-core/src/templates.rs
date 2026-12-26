use crate::models::{CompilerEngine, TemplateInfo};

pub fn list_templates() -> Vec<TemplateInfo> {
    vec![
        TemplateInfo {
            id: "paper".into(),
            name: "Academic Paper".into(),
            description: "Multi-file paper with sections, math, table, and BibTeX references.".into(),
            default_compiler: CompilerEngine::PdfLatex,
            main_file: "main.tex".into(),
        },
        TemplateInfo {
            id: "article".into(),
            name: "Article".into(),
            description: "Clean single-file LaTeX article with equations and a table.".into(),
            default_compiler: CompilerEngine::PdfLatex,
            main_file: "main.tex".into(),
        },
        TemplateInfo {
            id: "vietnamese".into(),
            name: "Vietnamese Document".into(),
            description: "Unicode Vietnamese document configured for XeLaTeX and Liberation Serif.".into(),
            default_compiler: CompilerEngine::XeLatex,
            main_file: "main.tex".into(),
        },
        TemplateInfo {
            id: "beamer".into(),
            name: "Beamer Slides".into(),
            description: "Presentation slide deck starter using the Beamer class.".into(),
            default_compiler: CompilerEngine::PdfLatex,
            main_file: "main.tex".into(),
        },
        TemplateInfo {
            id: "book".into(),
            name: "Book / Thesis".into(),
            description: "Multi-chapter book using \\include, TOC, theorems, appendix, and bibliography.".into(),
            default_compiler: CompilerEngine::PdfLatex,
            main_file: "main.tex".into(),
        },
        TemplateInfo {
            id: "blank".into(),
            name: "Blank Document".into(),
            description: "Minimal LaTeX document ready for custom structure.".into(),
            default_compiler: CompilerEngine::PdfLatex,
            main_file: "main.tex".into(),
        },
    ]
}

pub struct TemplateSeed {
    pub main_file: &'static str,
    pub default_compiler: CompilerEngine,
    pub files: Vec<(&'static str, &'static str)>,
}

pub fn get_template(template_id: &str) -> TemplateSeed {
    match template_id {
        "article" => TemplateSeed {
            main_file: "main.tex",
            default_compiler: CompilerEngine::PdfLatex,
            files: vec![("main.tex", ARTICLE_MAIN)],
        },
        "vietnamese" => TemplateSeed {
            main_file: "main.tex",
            default_compiler: CompilerEngine::XeLatex,
            files: vec![("main.tex", VIETNAMESE_MAIN)],
        },
        "beamer" => TemplateSeed {
            main_file: "main.tex",
            default_compiler: CompilerEngine::PdfLatex,
            files: vec![("main.tex", BEAMER_MAIN)],
        },
        "book" => TemplateSeed {
            main_file: "main.tex",
            default_compiler: CompilerEngine::PdfLatex,
            files: vec![
                ("main.tex", BOOK_MAIN),
                ("chapters/chapter1.tex", BOOK_CH1),
                ("chapters/chapter2.tex", BOOK_CH2),
            ],
        },
        "blank" => TemplateSeed {
            main_file: "main.tex",
            default_compiler: CompilerEngine::PdfLatex,
            files: vec![("main.tex", BLANK_MAIN)],
        },
        _ => TemplateSeed {
            main_file: "main.tex",
            default_compiler: CompilerEngine::PdfLatex,
            files: vec![
                ("main.tex", PAPER_MAIN),
                ("sections/introduction.tex", PAPER_INTRO),
                ("sections/methodology.tex", PAPER_METHOD),
                ("references.bib", PAPER_BIB),
            ],
        },
    }
}

const BLANK_MAIN: &str = r#"\documentclass[11pt,a4paper]{article}
\usepackage[utf8]{inputenc}
\usepackage{amsmath,amssymb}

\title{Untitled Document}
\author{Author Name}
\date{\today}

\begin{document}
\maketitle

Start writing your document here.

\end{document}
"#;

const ARTICLE_MAIN: &str = r#"\documentclass[11pt,a4paper]{article}
\usepackage[utf8]{inputenc}
\usepackage{amsmath,amssymb}
\usepackage{booktabs}
\usepackage{geometry}
\geometry{margin=2.5cm}

\title{FerroTeX Quick Start Article}
\author{Research Group}
\date{\today}

\begin{document}
\maketitle

\begin{abstract}
This starter article demonstrates equations, cross-references, and tables in FerroTeX. Press \texttt{Ctrl+S} to save and compile, or double-click anywhere in the PDF preview to jump back to the corresponding source line.
\end{abstract}

\section{Mathematical Formulation}
Consider the heat equation on a bounded domain $\Omega \subset \mathbb{R}^d$, written as
\begin{equation}
  \frac{\partial u}{\partial t} = \alpha \nabla^2 u + f(x, t),
  \label{eq:heat}
\end{equation}
where $\alpha > 0$ denotes the thermal diffusivity. Referring to Equation~\eqref{eq:heat} automatically resolves via LaTeX labels.

\section{Experimental Summary}
Table~\ref{tab:metrics} reports representative compilation timings across three engines.

\begin{table}[h]
  \centering
  \caption{Representative engine characteristics.}
  \label{tab:metrics}
  \begin{tabular}{@{}lcc@{}}
    \toprule
    Engine & Unicode Fonts & Typical Use \\
    \midrule
    pdfLaTeX & Via T1/enc & Standard papers \\
    XeLaTeX & Native OpenType & Multilingual docs \\
    LuaLaTeX & Native + Lua & Complex layouts \\
    \bottomrule
  \end{tabular}
\end{table}

\section{Conclusion}
Edit any section and watch the diagnostics drawer report errors and warnings directly alongside your source lines.

\end{document}
"#;

const PAPER_MAIN: &str = r#"\documentclass[11pt,a4paper]{article}
\usepackage[utf8]{inputenc}
\usepackage{amsmath,amssymb}
\usepackage{booktabs}
\usepackage{geometry}
\usepackage{hyperref}
\geometry{margin=2.5cm}

\title{FerroTeX: A Local-First LaTeX Workbench in Rust}
\author{FerroTeX Project}
\date{\today}

\begin{document}
\maketitle

\begin{abstract}
FerroTeX pairs an Axum-based Rust backend and local \texttt{latexmk} compilation pipeline with a CodeMirror~6 editor and PDF.js preview featuring bi-directional SyncTeX navigation. This multi-file template illustrates modular sections, cross-references, and bibliography citations.
\end{abstract}

\input{sections/introduction}
\input{sections/methodology}

\section{Summary}
Using Equation~\eqref{eq:latency} and the design summarized in Table~\ref{tab:architecture}, multi-file projects remain responsive even as document length grows.

\begin{table}[h]
  \centering
  \caption{Core modules of the FerroTeX workspace.}
  \label{tab:architecture}
  \begin{tabular}{@{}ll@{}}
    \toprule
    Module & Responsibility \\
    \midrule
    \texttt{ferrotex-core} & Storage, SQLite, compiler, log parser, SyncTeX \\
    \texttt{ferrotex-server} & REST API, WebSocket events, static SPA \\
    \texttt{web} & React workbench, CodeMirror~6, PDF.js \\
    \bottomrule
  \end{tabular}
\end{table}

\bibliographystyle{plain}
\bibliography{references}

\end{document}
"#;

const PAPER_INTRO: &str = r#"\section{Introduction}
\label{sec:intro}

Typesetting technical manuscripts requires fast compile-preview cycles, clear error diagnostics, and effortless navigation between source files and rendered pages~\cite{lamport1994,knuth1984}.

In this project:
\begin{itemize}
  \item Source files live under \texttt{src/} while build artifacts stay isolated in \texttt{build/}.
  \item Double-click the PDF preview to trigger inverse SyncTeX back to the exact line.
  \item Press \texttt{Ctrl+Alt+J} in the editor to highlight the current line inside the PDF.
  \item Type \verb|\ref{| or \verb|\cite{| to trigger project-aware autocomplete.
\end{itemize}
"#;

const PAPER_METHOD: &str = r#"\section{Methodology}
\label{sec:method}

Each compilation request acquires a per-project lock and invokes \texttt{latexmk} with \texttt{-synctex=1} and \texttt{-no-shell-escape}. Total interactive latency can be modeled as
\begin{equation}
  T_{\text{total}} = T_{\text{save}} + T_{\text{tex}} + T_{\text{parse}} + T_{\text{render}},
  \label{eq:latency}
\end{equation}
where $T_{\text{tex}}$ dominates for large documents and $T_{\text{parse}}$ maps raw TeX log output to structured diagnostics for inline display.

See Section~\ref{sec:intro} for an overview of the workspace layout.
"#;

const PAPER_BIB: &str = r#"@book{lamport1994,
  author    = {Leslie Lamport},
  title     = {{\LaTeX}: A Document Preparation System},
  edition   = {2nd},
  publisher = {Addison-Wesley},
  year      = {1994}
}

@book{knuth1984,
  author    = {Donald E. Knuth},
  title     = {The {\TeX}book},
  publisher = {Addison-Wesley},
  year      = {1984}
}
"#;

const VIETNAMESE_MAIN: &str = r#"\documentclass[12pt,a4paper]{article}
\usepackage{fontspec}
\setmainfont{Liberation Serif}
\setsansfont{Liberation Sans}
\setmonofont{DejaVu Sans Mono}
\usepackage{amsmath,amssymb}
\usepackage{geometry}
\geometry{margin=2.5cm}

\title{Tài liệu LaTeX Tiếng Việt với FerroTeX}
\author{Nhóm nghiên cứu FerroTeX}
\date{\today}

\begin{document}
\maketitle

\section{Giới thiệu}
Đây là mẫu tài liệu tiếng Việt sử dụng trình biên dịch \textbf{XeLaTeX} kết hợp gói \texttt{fontspec} để hiển thị đầy đủ dấu tiếng Việt với chất lượng in ấn cao.

Bạn có thể thử gõ công thức toán học ngay bên dưới:
\begin{equation}
  e^{i\pi} + 1 = 0, \qquad \int_{0}^{\infty} e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}.
  \label{eq:euler}
\end{equation}

\section{Hướng dẫn nhanh}
\begin{itemize}
  \item Nhấn \texttt{Ctrl+S} để lưu và biên dịch lại tài liệu.
  \item Nhấn \texttt{Ctrl+Alt+J} để đồng bộ vị trí con trỏ sang PDF (SyncTeX xuôi).
  \item Nhấp đúp vào bất kỳ vị trí nào trên PDF để quay lại dòng nguồn tương ứng (SyncTeX ngược).
\end{itemize}

Tham chiếu công thức~\eqref{eq:euler} được tạo tự động từ nhãn \verb|\label{eq:euler}|.

\end{document}
"#;

const BEAMER_MAIN: &str = r#"\documentclass{beamer}
\usetheme{Madrid}
\usepackage[utf8]{inputenc}
\usepackage{amsmath}

\title{FerroTeX Presentation}
\subtitle{Fast Local-First LaTeX Editing}
\author{FerroTeX Team}
\date{\today}

\begin{document}

\begin{frame}
  \titlepage
\end{frame}

\begin{frame}{Overview}
  \begin{itemize}
    \item Rust core built with Axum, SQLx, and Tokio
    \item CodeMirror~6 editor with inline TeX diagnostics
    \item PDF.js viewer with bi-directional SyncTeX
  \end{itemize}
\end{frame}

\begin{frame}{Sample Equation}
  Bayes' theorem relates posterior and prior probabilities:
  \[
    P(A \mid B) = \frac{P(B \mid A)\,P(A)}{P(B)}.
  \]
\end{frame}

\end{document}
"#;

const BOOK_MAIN: &str = r#"\documentclass[11pt,a4paper,twoside]{book}
\usepackage[utf8]{inputenc}
\usepackage{amsmath,amssymb,amsthm,booktabs,geometry,hyperref}
\geometry{margin=2.5cm}

\newtheorem{theorem}{Theorem}[chapter]

\title{Foundations of Typesetting Systems}
\author{FerroTeX Press}
\date{\today}

\begin{document}
\frontmatter
\maketitle
\tableofcontents

\mainmatter
\include{chapters/chapter1}
\include{chapters/chapter2}

\appendix
\chapter{Notation Summary}
This appendix summarizes symbols used throughout Chapters~\ref{ch:intro} and~\ref{ch:theory}.

\backmatter
\begin{thebibliography}{9}
\bibitem{knuth} D. E. Knuth, \textit{The \TeX book}, Addison-Wesley, 1984.
\end{thebibliography}
\end{document}
"#;

const BOOK_CH1: &str = r#"\chapter{Introduction to Document Engineering}
\label{ch:intro}
Modern technical books combine structured cross-references, mathematical proofs, and modular chapter files~\cite{knuth}.

\section{Chapter Organization}
Each chapter lives in its own file under \texttt{chapters/} and is included with \verb|\include|.
"#;

const BOOK_CH2: &str = r#"\chapter{Mathematical Foundations}
\label{ch:theory}
\begin{theorem}[Convergence]
\label{thm:conv}
For every $x \in \mathbb{R}$ with $|x| < 1$,
\[
  \sum_{k=0}^{\infty} x^k = \frac{1}{1 - x}.
\]
\end{theorem}
Theorem~\ref{thm:conv} builds on concepts introduced in Chapter~\ref{ch:intro}.
"#;
