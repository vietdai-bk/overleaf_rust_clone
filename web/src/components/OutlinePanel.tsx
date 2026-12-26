import type { OutlineHeading } from '../editor/latexLanguage';

interface OutlinePanelProps {
  headings: OutlineHeading[];
  onJump: (line: number) => void;
}

export function OutlinePanel({ headings, onJump }: OutlinePanelProps) {
  return (
    <div className="outline-section">
      <div className="sidebar-section-header">
        <span>Outline</span>
      </div>
      <div className="outline-list">
        {headings.length === 0 ? (
          <div className="empty-state-inline">
            Add <code>\section&#123;...&#125;</code> headings to see the outline.
          </div>
        ) : (
          headings.map((h, idx) => (
            <button
              key={`${h.line}-${idx}`}
              className="outline-item"
              style={{ paddingLeft: 8 + h.level * 12 }}
              onClick={() => onJump(h.line)}
              title={`Jump to line ${h.line}`}
            >
              <span className="outline-item-title">{h.title}</span>
              <span className="outline-item-line">{h.line}</span>
            </button>
          ))
        )}
      </div>
    </div>
  );
}
