import { useEffect, useState } from 'react';
import { Check, Copy, Link2, Trash2, UserPlus, X } from 'lucide-react';
import { api } from '../api/client';
import type { Project, ProjectMember, ProjectRole, ShareLink } from '../api/types';

interface ShareModalProps {
  open: boolean;
  project: Project | null;
  canManage: boolean;
  onClose: () => void;
  onToast: (msg: string, isError?: boolean) => void;
}

export function ShareModal({ open, project, canManage, onClose, onToast }: ShareModalProps) {
  const [members, setMembers] = useState<ProjectMember[]>([]);
  const [links, setLinks] = useState<ShareLink[]>([]);
  const [inviteEmail, setInviteEmail] = useState('');
  const [inviteRole, setInviteRole] = useState<ProjectRole>('editor');
  const [linkRole, setLinkRole] = useState<ProjectRole>('editor');
  const [copiedId, setCopiedId] = useState<string | null>(null);

  useEffect(() => {
    if (!open || !project) return;
    void api
      .listMembers(project.id)
      .then(setMembers)
      .catch(() => setMembers([]));
    if (canManage) {
      void api
        .listShareLinks(project.id)
        .then(setLinks)
        .catch(() => setLinks([]));
    } else {
      setLinks([]);
    }
  }, [open, project, canManage]);

  if (!open || !project) return null;

  const handleInvite = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const updated = await api.addMember(project.id, inviteEmail, inviteRole);
      setMembers(updated);
      setInviteEmail('');
      onToast('Collaborator added');
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to invite user', true);
    }
  };

  const handleCreateLink = async () => {
    try {
      const created = await api.createShareLink(project.id, linkRole);
      setLinks((prev) => [created, ...prev]);
      onToast('Share link created');
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to create share link', true);
    }
  };

  const copyShareUrl = async (link: ShareLink) => {
    const url = `${window.location.origin}/?share=${link.token}`;
    try {
      await navigator.clipboard.writeText(url);
      setCopiedId(link.id);
      window.setTimeout(() => setCopiedId(null), 1800);
      onToast('Share URL copied');
    } catch {
      onToast(url);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" style={{ width: 'min(560px, 100%)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>Share “{project.name}”</h2>
          <button className="btn-icon" aria-label="Close" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {canManage && (
            <section>
              <h3 className="modal-section-title">Invite collaborator by email</h3>
              <form className="inline-form" onSubmit={handleInvite}>
                <input
                  className="field-input"
                  style={{ flex: 1 }}
                  type="email"
                  placeholder="colleague@university.edu"
                  value={inviteEmail}
                  onChange={(e) => setInviteEmail(e.target.value)}
                  required
                />
                <select
                  className="engine-select"
                  value={inviteRole}
                  onChange={(e) => setInviteRole(e.target.value as ProjectRole)}
                >
                  <option value="editor">Can edit</option>
                  <option value="viewer">View only</option>
                </select>
                <button type="submit" className="btn btn-primary">
                  <UserPlus size={14} />
                  <span>Invite</span>
                </button>
              </form>
            </section>
          )}

          <section>
            <h3 className="modal-section-title">Members</h3>
            <div className="project-list">
              {members.map((m) => (
                <div key={m.user_id} className="member-row">
                  <span className="avatar-dot" style={{ background: m.color }}>
                    {m.display_name.slice(0, 1).toUpperCase()}
                  </span>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ fontWeight: 500 }}>{m.display_name}</div>
                    <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{m.email}</div>
                  </div>
                  <span className="tree-badge">{m.role}</span>
                  {canManage && m.role !== 'owner' && (
                    <button
                      className="btn-icon"
                      title="Remove member"
                      onClick={async () => {
                        await api.removeMember(project.id, m.user_id);
                        setMembers((prev) => prev.filter((x) => x.user_id !== m.user_id));
                      }}
                    >
                      <Trash2 size={13} />
                    </button>
                  )}
                </div>
              ))}
              {members.length === 0 && (
                <div className="empty-state-inline">No explicit members yet.</div>
              )}
            </div>
          </section>

          {canManage && (
            <section>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
                <h3 className="modal-section-title" style={{ margin: 0 }}>Share links</h3>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <select
                    className="engine-select"
                    value={linkRole}
                    onChange={(e) => setLinkRole(e.target.value as ProjectRole)}
                  >
                    <option value="editor">Can edit</option>
                    <option value="viewer">View only</option>
                  </select>
                  <button className="btn btn-subtle" onClick={() => void handleCreateLink()}>
                    <Link2 size={13} />
                    <span>Create link</span>
                  </button>
                </div>
              </div>

              <div className="project-list">
                {links.map((link) => (
                  <div key={link.id} className="member-row">
                    <span className="tree-badge">{link.role === 'editor' ? 'edit' : 'view'}</span>
                    <code className="share-url-preview">
                      {`${window.location.origin}/?share=${link.token}`}
                    </code>
                    <button
                      className="btn-icon"
                      title="Copy link"
                      onClick={() => void copyShareUrl(link)}
                    >
                      {copiedId === link.id ? <Check size={14} /> : <Copy size={14} />}
                    </button>
                    <button
                      className="btn-icon"
                      title="Revoke link"
                      onClick={async () => {
                        await api.revokeShareLink(project.id, link.id);
                        setLinks((prev) => prev.filter((x) => x.id !== link.id));
                        onToast('Share link revoked');
                      }}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                ))}
                {links.length === 0 && (
                  <div className="empty-state-inline">
                    Create a share link to invite collaborators with or without an account.
                  </div>
                )}
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
