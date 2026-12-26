import { useEffect, useState } from 'react';
import { History, RotateCcw, Save, X } from 'lucide-react';
import { api } from '../api/client';
import type { SnapshotDiffResponse, SnapshotSummary } from '../api/types';

interface HistoryModalProps {
  open: boolean;
  projectId: string | null;
  canEdit: boolean;
  refreshSeq: number;
  onClose: () => void;
  onRestored: () => Promise<void>;
  onToast: (msg: string, isError?: boolean) => void;
}

export function HistoryModal({
  open,
  projectId,
  canEdit,
  refreshSeq,
  onClose,
  onRestored,
  onToast,
}: HistoryModalProps) {
  const [snapshots, setSnapshots] = useState<SnapshotSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [diff, setDiff] = useState<SnapshotDiffResponse | null>(null);
  const [label, setLabel] = useState('');
  const [busy, setBusy] = useState(false);

  const loadList = async () => {
    if (!projectId) return;
    try {
      const list = await api.listSnapshots(projectId);
      setSnapshots(list);
      if (list.length > 0 && (!selectedId || !list.some((s) => s.id === selectedId))) {
        setSelectedId(list[0].id);
      }
    } catch {
      setSnapshots([]);
    }
  };

  useEffect(() => {
    if (!open || !projectId) return;
    void loadList();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, projectId, refreshSeq]);

  useEffect(() => {
    if (!open || !projectId || !selectedId) {
      setDiff(null);
      return;
    }
    void api
      .diffSnapshot(projectId, selectedId, 'current')
      .then(setDiff)
      .catch(() => setDiff(null));
  }, [open, projectId, selectedId, refreshSeq]);

  if (!open || !projectId) return null;

  const handleSaveSnapshot = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const snap = await api.createSnapshot(projectId, label.trim() || undefined);
      setLabel('');
      setSnapshots((prev) => [snap, ...prev]);
      setSelectedId(snap.id);
      onToast('Snapshot saved');
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to save snapshot', true);
    } finally {
      setBusy(false);
    }
  };

  const handleRestore = async (filePath?: string) => {
    if (!selectedId) return;
    const promptMsg = filePath
      ? `Restore "${filePath}" to this snapshot? A "Before restore" backup will be created.`
      : 'Restore the entire project to this snapshot? A "Before restore" backup will be created.';
    if (!window.confirm(promptMsg)) return;
    setBusy(true);
    try {
      await api.restoreSnapshot(projectId, selectedId, filePath);
      await onRestored();
      await loadList();
      onToast(filePath ? `Restored ${filePath}` : 'Project restored');
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Restore failed', true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(960px, 95vw)', height: 'min(78vh, 720px)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <History size={16} />
            <h2>Version History</h2>
          </div>
          <button className="btn-icon" aria-label="Close" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="history-layout">
          <aside className="history-sidebar">
            {canEdit && (
              <form className="history-save-form" onSubmit={handleSaveSnapshot}>
                <input
                  className="field-input"
                  style={{ height: 28, fontSize: 12 }}
                  placeholder="Label (e.g. Draft 1)"
                  value={label}
                  onChange={(e) => setLabel(e.target.value)}
                />
                <button type="submit" className="btn btn-primary" style={{ height: 28 }} disabled={busy}>
                  <Save size={12} />
                  <span>Save</span>
                </button>
              </form>
            )}

            <div className="history-list">
              {snapshots.map((s) => (
                <button
                  key={s.id}
                  className={`history-item ${selectedId === s.id ? 'active' : ''}`}
                  onClick={() => setSelectedId(s.id)}
                >
                  <div className="history-item-title">
                    <span>{s.label || (s.is_auto ? 'Auto-saved compile' : 'Snapshot')}</span>
                    {s.is_auto && <span className="tree-badge">auto</span>}
                  </div>
                  <div className="history-item-sub">
                    {s.author_name} · {new Date(s.created_at).toLocaleString()} · {s.file_count} files
                  </div>
                </button>
              ))}
              {snapshots.length === 0 && (
                <div className="empty-state-inline">
                  No snapshots yet. Save a version or compile cleanly to record one automatically.
                </div>
              )}
            </div>
          </aside>

          <section className="history-diff-pane">
            {selectedId ? (
              <>
                <div className="history-diff-header">
                  <div>
                    <strong>{diff?.from_label ?? 'Snapshot'}</strong>
                    <span style={{ color: 'var(--ink-muted)' }}> → {diff?.to_label ?? 'Current workspace'}</span>
                  </div>
                  {canEdit && (
                    <button
                      className="btn btn-subtle"
                      style={{ height: 26, fontSize: 12 }}
                      disabled={busy}
                      onClick={() => void handleRestore()}
                    >
                      <RotateCcw size={12} />
                      <span>Restore all</span>
                    </button>
                  )}
                </div>

                <div className="history-diff-scroll">
                  {!diff || diff.files.length === 0 ? (
                    <div className="empty-state-inline" style={{ padding: 20 }}>
                      No differences between this snapshot and the current workspace.
                    </div>
                  ) : (
                    diff.files.map((file) => (
                      <div key={file.path} className="diff-file-card">
                        <div className="diff-file-header">
                          <span style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>
                            {file.path}
                          </span>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                            <span className="diff-stat-add">+{file.additions}</span>
                            <span className="diff-stat-del">-{file.deletions}</span>
                            <span className="tree-badge">{file.status}</span>
                            {canEdit && file.status !== 'added' && (
                              <button
                                className="btn btn-ghost"
                                style={{ height: 22, fontSize: 11.5, padding: '0 6px' }}
                                onClick={() => void handleRestore(file.path)}
                              >
                                Restore file
                              </button>
                            )}
                          </div>
                        </div>

                        {file.is_binary ? (
                          <div className="empty-state-inline">Binary file changed.</div>
                        ) : (
                          <div className="diff-lines">
                            {file.hunks.map((hunk, hi) => (
                              <div key={hi}>
                                <div className="diff-hunk-hdr">
                                  @@ -{hunk.old_start} +{hunk.new_start} @@
                                </div>
                                {hunk.lines.map((line, li) => (
                                  <div key={li} className={`diff-line ${line.kind}`}>
                                    <span className="diff-ln">{line.old_line ?? ''}</span>
                                    <span className="diff-ln">{line.new_line ?? ''}</span>
                                    <span className="diff-sign">
                                      {line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' '}
                                    </span>
                                    <span className="diff-text">{line.text}</span>
                                  </div>
                                ))}
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    ))
                  )}
                </div>
              </>
            ) : (
              <div className="empty-state-inline" style={{ padding: 24 }}>
                Select a snapshot on the left to inspect changes.
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
