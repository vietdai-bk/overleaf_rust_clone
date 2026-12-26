import { useMemo, useState } from 'react';
import { ChevronDown, ChevronUp, Terminal } from 'lucide-react';
import type { CompileResult, Diagnostic } from '../api/types';

interface LogsDrawerProps {
  compileResult: CompileResult | null;
  open: boolean;
  height: number;
  onToggleOpen: () => void;
  onSelectDiagnostic: (diag: Diagnostic) => void;
}

export function LogsDrawer({
  compileResult,
  open,
  height,
  onToggleOpen,
  onSelectDiagnostic,
}: LogsDrawerProps) {
  const [tab, setTab] = useState<'issues' | 'raw'>('issues');
  const [search, setSearch] = useState('');

  const diagnostics = compileResult?.diagnostics ?? [];
  const counts = useMemo(() => {
    let errors = 0;
    let warnings = 0;
    let info = 0;
    for (const d of diagnostics) {
      if (d.severity === 'error') errors++;
      else if (d.severity === 'warning') warnings++;
      else info++;
    }
    return { errors, warnings, info };
  }, [diagnostics]);

  const filteredLog = useMemo(() => {
    const raw = compileResult?.raw_log ?? '';
    if (!search.trim()) return raw;
    const q = search.toLowerCase();
    return raw
      .split('\n')
      .filter((line) => line.toLowerCase().includes(q))
      .join('\n');
  }, [compileResult?.raw_log, search]);

  return (
    <div className="logs-drawer" style={{ height: open ? height : 32 }}>
      <div className="logs-header">
        <div className="logs-tabs">
          <button
            className={`logs-tab ${tab === 'issues' && open ? 'active' : ''}`}
            onClick={() => {
              setTab('issues');
              if (!open) onToggleOpen();
            }}
          >
            <span>Issues</span>
            {counts.errors > 0 && <span className="issue-badge error">{counts.errors}</span>}
            {counts.warnings > 0 && <span className="issue-badge warning">{counts.warnings}</span>}
            {counts.errors === 0 && counts.warnings === 0 && counts.info > 0 && (
              <span className="issue-badge info">{counts.info}</span>
            )}
          </button>
          <button
            className={`logs-tab ${tab === 'raw' && open ? 'active' : ''}`}
            onClick={() => {
              setTab('raw');
              if (!open) onToggleOpen();
            }}
          >
            <Terminal size={12} />
            <span>Raw Log</span>
          </button>
        </div>

        <button
          className="btn-icon"
          style={{ width: 24, height: 24 }}
          title={open ? 'Collapse logs' : 'Expand logs'}
          aria-label={open ? 'Collapse logs' : 'Expand logs'}
          onClick={onToggleOpen}
        >
          {open ? <ChevronDown size={14} /> : <ChevronUp size={14} />}
        </button>
      </div>

      {open && (
        <div className="logs-body">
          {tab === 'issues' ? (
            diagnostics.length === 0 ? (
              <div className="empty-state-inline">
                {compileResult
                  ? 'No errors or warnings reported.'
                  : 'Compile the project to view diagnostics.'}
              </div>
            ) : (
              diagnostics.map((diag, idx) => (
                <button
                  key={`${diag.file}-${diag.line ?? 0}-${idx}`}
                  className="issue-row"
                  onClick={() => onSelectDiagnostic(diag)}
                >
                  <span className={`issue-badge ${diag.severity}`}>
                    {diag.severity === 'error'
                      ? 'Error'
                      : diag.severity === 'warning'
                        ? 'Warn'
                        : 'Box'}
                  </span>
                  <div className="issue-main">
                    <div className="issue-msg">{diag.message}</div>
                    {diag.context && <div className="issue-context">{diag.context}</div>}
                    <div className="issue-loc">
                      {diag.file}
                      {diag.line ? `:${diag.line}` : ''}
                    </div>
                  </div>
                </button>
              ))
            )
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
              <div className="raw-log-toolbar">
                <input
                  className="raw-log-search"
                  placeholder="Filter log lines..."
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                />
              </div>
              <pre className="raw-log-pre">
                {filteredLog || (compileResult ? '(No matching lines)' : 'No log available yet.')}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
