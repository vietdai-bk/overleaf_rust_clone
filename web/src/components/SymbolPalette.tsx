import { useEffect, useRef, useState } from 'react';
import katex from 'katex';

interface SymbolItem {
  tex: string;
  insert: string;
}

const CATEGORIES: Record<string, SymbolItem[]> = {
  Greek: [
    { tex: '\\alpha', insert: '\\alpha' },
    { tex: '\\beta', insert: '\\beta' },
    { tex: '\\gamma', insert: '\\gamma' },
    { tex: '\\delta', insert: '\\delta' },
    { tex: '\\epsilon', insert: '\\varepsilon' },
    { tex: '\\theta', insert: '\\theta' },
    { tex: '\\lambda', insert: '\\lambda' },
    { tex: '\\mu', insert: '\\mu' },
    { tex: '\\pi', insert: '\\pi' },
    { tex: '\\sigma', insert: '\\sigma' },
    { tex: '\\phi', insert: '\\varphi' },
    { tex: '\\omega', insert: '\\omega' },
    { tex: '\\Gamma', insert: '\\Gamma' },
    { tex: '\\Delta', insert: '\\Delta' },
    { tex: '\\Sigma', insert: '\\Sigma' },
    { tex: '\\Omega', insert: '\\Omega' },
  ],
  Operators: [
    { tex: '\\frac{a}{b}', insert: '\\frac{}{}' },
    { tex: '\\sqrt{x}', insert: '\\sqrt{}' },
    { tex: '\\sum', insert: '\\sum_{i=1}^{n}' },
    { tex: '\\prod', insert: '\\prod_{i=1}^{n}' },
    { tex: '\\int', insert: '\\int_{a}^{b}' },
    { tex: '\\iint', insert: '\\iint' },
    { tex: '\\partial', insert: '\\partial' },
    { tex: '\\nabla', insert: '\\nabla' },
    { tex: '\\infty', insert: '\\infty' },
    { tex: '\\pm', insert: '\\pm' },
    { tex: '\\cdot', insert: '\\cdot' },
    { tex: '\\times', insert: '\\times' },
    { tex: '\\otimes', insert: '\\otimes' },
    { tex: '\\oplus', insert: '\\oplus' },
    { tex: '\\lim', insert: '\\lim_{x \\to \\infty}' },
    { tex: '\\binom{n}{k}', insert: '\\binom{n}{k}' },
  ],
  Relations: [
    { tex: '\\leq', insert: '\\leq' },
    { tex: '\\geq', insert: '\\geq' },
    { tex: '\\neq', insert: '\\neq' },
    { tex: '\\approx', insert: '\\approx' },
    { tex: '\\equiv', insert: '\\equiv' },
    { tex: '\\sim', insert: '\\sim' },
    { tex: '\\propto', insert: '\\propto' },
    { tex: '\\ll', insert: '\\ll' },
    { tex: '\\gg', insert: '\\gg' },
    { tex: '\\perp', insert: '\\perp' },
    { tex: '\\parallel', insert: '\\parallel' },
    { tex: '\\mid', insert: '\\mid' },
  ],
  'Arrows & Sets': [
    { tex: '\\rightarrow', insert: '\\to' },
    { tex: '\\leftarrow', insert: '\\leftarrow' },
    { tex: '\\Rightarrow', insert: '\\Rightarrow' },
    { tex: '\\Leftrightarrow', insert: '\\Leftrightarrow' },
    { tex: '\\mapsto', insert: '\\mapsto' },
    { tex: '\\in', insert: '\\in' },
    { tex: '\\notin', insert: '\\notin' },
    { tex: '\\subset', insert: '\\subset' },
    { tex: '\\subseteq', insert: '\\subseteq' },
    { tex: '\\cup', insert: '\\cup' },
    { tex: '\\cap', insert: '\\cap' },
    { tex: '\\emptyset', insert: '\\emptyset' },
    { tex: '\\forall', insert: '\\forall' },
    { tex: '\\exists', insert: '\\exists' },
    { tex: '\\mathbb{R}', insert: '\\mathbb{R}' },
    { tex: '\\mathbb{N}', insert: '\\mathbb{N}' },
  ],
};

interface SymbolPaletteProps {
  onInsert: (snippet: string) => void;
  onClose: () => void;
}

export function SymbolPalette({ onInsert, onClose }: SymbolPaletteProps) {
  const categoryNames = Object.keys(CATEGORIES);
  const [active, setActive] = useState(categoryNames[0]);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const onMouseDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('mousedown', onMouseDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onMouseDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [onClose]);

  return (
    <div ref={rootRef} className="symbol-palette" role="dialog" aria-label="LaTeX symbol palette">
      <div className="symbol-tabs">
        {categoryNames.map((cat) => (
          <button
            key={cat}
            className={`logs-tab ${active === cat ? 'active' : ''}`}
            style={{ height: 22, fontSize: 11, padding: '0 7px' }}
            onClick={() => setActive(cat)}
          >
            {cat}
          </button>
        ))}
      </div>
      <div className="symbol-grid">
        {CATEGORIES[active].map((item) => {
          const html = katex.renderToString(item.tex, { throwOnError: false, strict: false });
          return (
            <button
              key={item.tex}
              className="symbol-tile"
              title={item.insert}
              onClick={() => {
                onInsert(item.insert);
                onClose();
              }}
              dangerouslySetInnerHTML={{ __html: html }}
            />
          );
        })}
      </div>
    </div>
  );
}
