import { useState } from 'react';
import { CheckCircle2, RotateCcw, Send, Trash2, X } from 'lucide-react';
import type { CommentThread } from '../api/types';

export interface PendingCommentDraft {
  filePath: string;
  lineStart: number;
  lineEnd: number;
  quote: string;
}

interface CommentsPanelProps {
  open: boolean;
  threads: CommentThread[];
  activePath: string | null;
  canEdit: boolean;
  draft: PendingCommentDraft | null;
  onClose: () => void;
  onCancelDraft: () => void;
  onCreate: (draft: PendingCommentDraft, body: string) => Promise<void>;
  onReply: (threadId: string, body: string) => Promise<void>;
  onToggleResolve: (threadId: string, resolved: boolean) => Promise<void>;
  onDelete: (threadId: string) => Promise<void>;
  onJumpToThread: (thread: CommentThread) => void;
}

export function CommentsPanel({
  open,
  threads,
  activePath,
  canEdit,
  draft,
  onClose,
  onCancelDraft,
  onCreate,
  onReply,
  onToggleResolve,
  onDelete,
  onJumpToThread,
}: CommentsPanelProps) {
  const [filter, setFilter] = useState<'open' | 'all'>('open');
  const [scope, setScope] = useState<'all' | 'file'>('all');
  const [draftBody, setDraftBody] = useState('');
  const [replyBodies, setReplyBodies] = useState<Record<string, string>>({});

  if (!open) return null;

  const visible = threads.filter((t) => {
    if (filter === 'open' && t.resolved) return false;
    if (scope === 'file' && activePath && t.file_path !== activePath) return false;
    return true;
  });

  return (
    <aside className="comments-panel">
      <div className="sidebar-section-header">
        <span>Review Comments</span>
        <button className="btn-icon" aria-label="Close comments" onClick={onClose}>
          <X size={14} />
        </button>
      </div>

      <div className="comments-filters">
        <button
          className={`logs-tab ${filter === 'open' ? 'active' : ''}`}
          onClick={() => setFilter('open')}
        >
          Open
        </button>
        <button
          className={`logs-tab ${filter === 'all' ? 'active' : ''}`}
          onClick={() => setFilter('all')}
        >
          All
        </button>
        <span style={{ flex: 1 }} />
        <button
          className={`logs-tab ${scope === 'file' ? 'active' : ''}`}
          onClick={() => setScope((s) => (s === 'file' ? 'all' : 'file'))}
          title="Filter to current file"
        >
          {scope === 'file' ? 'This file' : 'All files'}
        </button>
      </div>

      <div className="comments-scroll">
        {draft && canEdit && (
          <div className="comment-card draft">
            <div className="comment-loc">
              {draft.filePath}:{draft.lineStart}
              {draft.lineEnd > draft.lineStart ? `–${draft.lineEnd}` : ''}
            </div>
            {draft.quote && <blockquote className="comment-quote">{draft.quote}</blockquote>}
            <textarea
              autoFocus
              className="comment-textarea"
              rows={3}
              placeholder="Write a comment..."
              value={draftBody}
              onChange={(e) => setDraftBody(e.target.value)}
            />
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
              <button
                className="btn btn-ghost"
                style={{ height: 26, fontSize: 12 }}
                onClick={() => {
                  setDraftBody('');
                  onCancelDraft();
                }}
              >
                Cancel
              </button>
              <button
                className="btn btn-primary"
                style={{ height: 26, fontSize: 12 }}
                disabled={!draftBody.trim()}
                onClick={async () => {
                  await onCreate(draft, draftBody.trim());
                  setDraftBody('');
                }}
              >
                Comment
              </button>
            </div>
          </div>
        )}

        {visible.map((thread) => (
          <div key={thread.id} className={`comment-card ${thread.resolved ? 'resolved' : ''}`}>
            <div className="comment-card-header">
              <button className="comment-loc-btn" onClick={() => onJumpToThread(thread)}>
                {thread.file_path}:{thread.line_start}
              </button>
              {canEdit && (
                <div style={{ display: 'flex', gap: 2 }}>
                  <button
                    className="btn-icon"
                    style={{ width: 22, height: 22 }}
                    title={thread.resolved ? 'Reopen thread' : 'Resolve thread'}
                    onClick={() => void onToggleResolve(thread.id, !thread.resolved)}
                  >
                    {thread.resolved ? <RotateCcw size={12} /> : <CheckCircle2 size={12} />}
                  </button>
                  <button
                    className="btn-icon"
                    style={{ width: 22, height: 22 }}
                    title="Delete thread"
                    onClick={() => void onDelete(thread.id)}
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
              )}
            </div>

            {thread.quote && <blockquote className="comment-quote">{thread.quote}</blockquote>}

            <div className="comment-messages">
              {thread.messages.map((m) => (
                <div key={m.id} className="comment-msg">
                  <div className="comment-msg-meta">
                    <span className="avatar-dot tiny" style={{ background: m.author_color }}>
                      {m.author_name.slice(0, 1).toUpperCase()}
                    </span>
                    <strong>{m.author_name}</strong>
                  </div>
                  <div className="comment-msg-body">{m.body}</div>
                </div>
              ))}
            </div>

            {canEdit && !thread.resolved && (
              <form
                className="comment-reply-form"
                onSubmit={async (e) => {
                  e.preventDefault();
                  const body = (replyBodies[thread.id] ?? '').trim();
                  if (!body) return;
                  await onReply(thread.id, body);
                  setReplyBodies((prev) => ({ ...prev, [thread.id]: '' }));
                }}
              >
                <input
                  className="field-input"
                  style={{ height: 26, fontSize: 12, flex: 1 }}
                  placeholder="Reply..."
                  value={replyBodies[thread.id] ?? ''}
                  onChange={(e) =>
                    setReplyBodies((prev) => ({ ...prev, [thread.id]: e.target.value }))
                  }
                />
                <button
                  type="submit"
                  className="btn-icon"
                  style={{ width: 26, height: 26 }}
                  aria-label="Send reply"
                >
                  <Send size={13} />
                </button>
              </form>
            )}
          </div>
        ))}

        {visible.length === 0 && !draft && (
          <div className="empty-state-inline" style={{ padding: 14 }}>
            No {filter === 'open' ? 'open ' : ''}comments yet. Select text in the editor and press{' '}
            <code>Ctrl+Shift+M</code> or click the comment icon to start a thread.
          </div>
        )}
      </div>
    </aside>
  );
}
