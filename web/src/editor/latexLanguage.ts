import { HighlightStyle, StreamLanguage, syntaxHighlighting } from '@codemirror/language';
import { tags } from '@lezer/highlight';
import type { Completion, CompletionContext, CompletionResult } from '@codemirror/autocomplete';

interface LatexState {
  mathInline: boolean;
  mathDisplay: boolean;
}

const latexStream = StreamLanguage.define<LatexState>({
  name: 'latex',
  startState: () => ({ mathInline: false, mathDisplay: false }),
  token(stream, state) {
    if (stream.match('%')) {
      stream.skipToEnd();
      return 'comment';
    }

    if (stream.match('$$')) {
      state.mathDisplay = !state.mathDisplay;
      return 'number';
    }
    if (stream.match('\\[') || stream.match('\\]')) {
      state.mathDisplay = stream.current() === '\\[';
      return 'number';
    }
    if (stream.match('\\(') || stream.match('\\)')) {
      state.mathInline = stream.current() === '\\(';
      return 'number';
    }
    if (stream.match('$')) {
      state.mathInline = !state.mathInline;
      return 'number';
    }

    if (stream.match(/\\(?:begin|end)(?=\{)/)) {
      return 'definitionKeyword';
    }

    if (stream.match(/\\[a-zA-Z@]+\*?/)) {
      return 'keyword';
    }
    if (stream.match(/\\./)) {
      return 'escape';
    }

    if (stream.match(/[{}[\]]/)) {
      return 'bracket';
    }

    if (state.mathInline || state.mathDisplay) {
      stream.next();
      return 'number';
    }

    stream.next();
    return null;
  },
  languageData: {
    commentTokens: { line: '%' },
  },
});

export const latexHighlightStyle = HighlightStyle.define([
  { tag: tags.comment, color: 'var(--syntax-comment)', fontStyle: 'italic' },
  { tag: tags.keyword, color: 'var(--syntax-command)', fontWeight: '500' },
  { tag: tags.definitionKeyword, color: 'var(--syntax-env)', fontWeight: '600' },
  { tag: tags.number, color: 'var(--syntax-math)' },
  { tag: tags.bracket, color: 'var(--syntax-brace)' },
  { tag: tags.escape, color: 'var(--syntax-string)' },
]);

export const latexLanguageSupport = [latexStream, syntaxHighlighting(latexHighlightStyle)];

const COMMON_COMMANDS: Completion[] = [
  { label: '\\section', apply: '\\section{', type: 'keyword', detail: 'Section heading' },
  { label: '\\subsection', apply: '\\subsection{', type: 'keyword', detail: 'Subsection heading' },
  { label: '\\subsubsection', apply: '\\subsubsection{', type: 'keyword', detail: 'Subsubsection' },
  { label: '\\chapter', apply: '\\chapter{', type: 'keyword', detail: 'Chapter heading' },
  { label: '\\textbf', apply: '\\textbf{', type: 'function', detail: 'Bold text' },
  { label: '\\textit', apply: '\\textit{', type: 'function', detail: 'Italic text' },
  { label: '\\emph', apply: '\\emph{', type: 'function', detail: 'Emphasis' },
  { label: '\\texttt', apply: '\\texttt{', type: 'function', detail: 'Monospace text' },
  { label: '\\usepackage', apply: '\\usepackage{', type: 'keyword', detail: 'Load package' },
  { label: '\\input', apply: '\\input{', type: 'keyword', detail: 'Include .tex file' },
  { label: '\\include', apply: '\\include{', type: 'keyword', detail: 'Include with pagebreak' },
  { label: '\\label', apply: '\\label{', type: 'function', detail: 'Define reference label' },
  { label: '\\ref', apply: '\\ref{', type: 'function', detail: 'Cross-reference' },
  { label: '\\eqref', apply: '\\eqref{', type: 'function', detail: 'Equation reference' },
  { label: '\\cite', apply: '\\cite{', type: 'function', detail: 'Bibliography citation' },
  { label: '\\frac', apply: '\\frac{}{}', type: 'function', detail: 'Fraction' },
  { label: '\\sqrt', apply: '\\sqrt{', type: 'function', detail: 'Square root' },
  { label: '\\sum', apply: '\\sum_{i=1}^{n}', type: 'function', detail: 'Summation' },
  { label: '\\int', apply: '\\int_{a}^{b}', type: 'function', detail: 'Integral' },
  { label: '\\includegraphics', apply: '\\includegraphics[width=0.8\\linewidth]{', type: 'function', detail: 'Embed image' },
  { label: '\\begin{equation}', apply: '\\begin{equation}\n  \n  \\label{eq:}\n\\end{equation}', type: 'class', detail: 'Numbered equation' },
  { label: '\\begin{align}', apply: '\\begin{align}\n  \n\\end{align}', type: 'class', detail: 'Aligned equations' },
  { label: '\\begin{figure}', apply: '\\begin{figure}[h]\n  \\centering\n  \\caption{}\n  \\label{fig:}\n\\end{figure}', type: 'class', detail: 'Figure float' },
  { label: '\\begin{table}', apply: '\\begin{table}[h]\n  \\centering\n  \\caption{}\n  \\label{tab:}\n  \\begin{tabular}{@{}lc@{}}\n    \\toprule\n    A & B \\\\\n    \\midrule\n    1 & 2 \\\\\n    \\bottomrule\n  \\end{tabular}\n\\end{table}', type: 'class', detail: 'Table float' },
  { label: '\\begin{itemize}', apply: '\\begin{itemize}\n  \\item \n\\end{itemize}', type: 'class', detail: 'Bullet list' },
  { label: '\\begin{enumerate}', apply: '\\begin{enumerate}\n  \\item \n\\end{enumerate}', type: 'class', detail: 'Numbered list' },
  { label: '\\begin{abstract}', apply: '\\begin{abstract}\n  \n\\end{abstract}', type: 'class', detail: 'Abstract block' },
  { label: '\\begin{frame}', apply: '\\begin{frame}{Title}\n  \n\\end{frame}', type: 'class', detail: 'Beamer slide' },
];

export interface OutlineHeading {
  level: number;
  title: string;
  line: number;
}

export function extractOutline(source: string): OutlineHeading[] {
  const headings: OutlineHeading[] = [];
  const lines = source.split('\n');
  const re = /\\(part|chapter|section|subsection|subsubsection)\*?\s*\{([^}]*)\}/;
  const levels: Record<string, number> = {
    part: 0,
    chapter: 0,
    section: 1,
    subsection: 2,
    subsubsection: 3,
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].replace(/(?<!\\)%.*$/, '');
    const m = line.match(re);
    if (m) {
      headings.push({
        level: levels[m[1]] ?? 1,
        title: m[2].trim() || '(Untitled)',
        line: i + 1,
      });
    }
  }
  return headings;
}

export function extractLabelsAndCitations(contentsByPath: Record<string, string>): {
  labels: string[];
  citations: string[];
} {
  const labelSet = new Set<string>();
  const citeSet = new Set<string>();
  const labelRe = /\\label\{([^}]+)\}/g;
  const citeRe = /@\w+\s*\{\s*([^,\s]+)\s*,/g;

  for (const [path, text] of Object.entries(contentsByPath)) {
    if (path.endsWith('.bib')) {
      let m: RegExpExecArray | null;
      while ((m = citeRe.exec(text)) !== null) {
        citeSet.add(m[1].trim());
      }
    } else if (path.endsWith('.tex') || path.endsWith('.inc')) {
      let m: RegExpExecArray | null;
      while ((m = labelRe.exec(text)) !== null) {
        labelSet.add(m[1].trim());
      }
    }
  }

  return {
    labels: Array.from(labelSet).sort(),
    citations: Array.from(citeSet).sort(),
  };
}

export function createLatexCompletionSource(
  getIndex: () => { labels: string[]; citations: string[] },
) {
  return (context: CompletionContext): CompletionResult | null => {
    const refMatch = context.matchBefore(/\\(?:eq|page|auto|name)?ref\{[^}]*/);
    if (refMatch) {
      const { labels } = getIndex();
      const braceIdx = refMatch.text.indexOf('{');
      return {
        from: refMatch.from + braceIdx + 1,
        options: labels.map((l) => ({ label: l, type: 'variable', detail: 'label' })),
      };
    }

    const citeMatch = context.matchBefore(/\\(?:text|parent|auto|multi)?cite[a-z]*\{[^}]*/);
    if (citeMatch) {
      const { citations } = getIndex();
      const lastDelim = Math.max(citeMatch.text.lastIndexOf('{'), citeMatch.text.lastIndexOf(','));
      return {
        from: citeMatch.from + lastDelim + 1,
        options: citations.map((c) => ({ label: c, type: 'constant', detail: 'citation' })),
      };
    }

    const cmdMatch = context.matchBefore(/\\[a-zA-Z]*/);
    if (cmdMatch && (cmdMatch.from < cmdMatch.to || context.explicit)) {
      return {
        from: cmdMatch.from,
        options: COMMON_COMMANDS,
      };
    }

    return null;
  };
}
