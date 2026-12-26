import { useMemo } from 'react';
import katex from 'katex';
import { X } from 'lucide-react';

export interface MathContext {
  tex: string;
  displayMode: boolean;
}

export function extractMathAtOffset(doc: string, offset: number): MathContext | null {
  // 1. Environment blocks: equation, align, gather (with optional *)
  const envRe =
    /\\begin\{(equation|align|gather|multline)\*?\}([\s\S]*?)\\end\{\1\*?\}/g;
  let m: RegExpExecArray | null;
  while ((m = envRe.exec(doc)) !== null) {
    const start = m.index;
    const end = start + m[0].length;
    if (offset >= start && offset <= end) {
      const inner = m[2].replace(/\\label\{[^}]*\}/g, '').trim();
      const envName = m[1];
      const wrapped =
        envName === 'align' || envName === 'gather'
          ? `\\begin{${envName}*}${inner}\\end{${envName}*}`
          : inner;
      return wrapped ? { tex: wrapped, displayMode: true } : null;
    }
  }

  // 2. Display math: \[ ... \]
  const brkRe = /\\\[([\s\S]*?)\\\]/g;
  while ((m = brkRe.exec(doc)) !== null) {
    if (offset >= m.index && offset <= m.index + m[0].length) {
      const tex = m[1].replace(/\\label\{[^}]*\}/g, '').trim();
      return tex ? { tex, displayMode: true } : null;
    }
  }

  // 3. Display math: $$ ... $$
  const ddRe = /\$\$([\s\S]*?)\$\$/g;
  while ((m = ddRe.exec(doc)) !== null) {
    if (offset >= m.index && offset <= m.index + m[0].length) {
      const tex = m[1].trim();
      return tex ? { tex, displayMode: true } : null;
    }
  }

  // 4. Inline math: \( ... \)
  const parRe = /\\\(([\s\S]*?)\\\)/g;
  while ((m = parRe.exec(doc)) !== null) {
    if (offset >= m.index && offset <= m.index + m[0].length) {
      const tex = m[1].trim();
      return tex ? { tex, displayMode: false } : null;
    }
  }

  // 5. Inline math: $ ... $ (single line, unescaped)
  const lineStart = doc.lastIndexOf('\n', Math.max(0, offset - 1)) + 1;
  const lineEndRaw = doc.indexOf('\n', offset);
  const lineEnd = lineEndRaw === -1 ? doc.length : lineEndRaw;
  const line = doc.slice(lineStart, lineEnd);
  const rel = offset - lineStart;

  const dollarPositions: number[] = [];
  for (let i = 0; i < line.length; i++) {
    if (line[i] === '%' && (i === 0 || line[i - 1] !== '\\')) break;
    if (line[i] === '$' && (i === 0 || line[i - 1] !== '\\')) {
      if (line[i + 1] === '$') {
        i++;
        continue;
      }
      dollarPositions.push(i);
    }
  }
  for (let k = 0; k + 1 < dollarPositions.length; k += 2) {
    const a = dollarPositions[k];
    const b = dollarPositions[k + 1];
    if (rel >= a && rel <= b + 1) {
      const tex = line.slice(a + 1, b).trim();
      return tex ? { tex, displayMode: false } : null;
    }
  }

  return null;
}

interface MathPreviewBarProps {
  math: MathContext;
  onDismiss: () => void;
}

export function MathPreviewBar({ math, onDismiss }: MathPreviewBarProps) {
  const html = useMemo(() => {
    try {
      return katex.renderToString(math.tex, {
        displayMode: math.displayMode,
        throwOnError: false,
        strict: false,
      });
    } catch {
      return '';
    }
  }, [math.tex, math.displayMode]);

  if (!html) return null;

  return (
    <div className="math-preview-bar">
      <div className="math-preview-label">Math</div>
      <div
        className="math-preview-content"
        dangerouslySetInnerHTML={{ __html: html }}
      />
      <button
        className="btn-icon"
        style={{ width: 22, height: 22 }}
        title="Hide live math preview"
        aria-label="Hide math preview"
        onClick={onDismiss}
      >
        <X size={12} />
      </button>
    </div>
  );
}
