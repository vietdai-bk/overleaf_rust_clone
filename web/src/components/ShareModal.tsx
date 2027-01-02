import { useEffect, useRef, useState } from 'react';
import { Check, Copy, Eye, Link2, LogOut, Pencil, Search, Trash2, UserPlus, X } from 'lucide-react';
import { api } from '../api/client';
import type {
  Project,
  ProjectMember,
  ProjectRole,
  ShareLink,
  UserSearchHit,
} from '../api/types';

interface ShareModalProps {
  open: boolean;
  project: Project | null;
  canManage: boolean;
  currentUserId?: string;
  allowGuestShare?: boolean;
  onlineUserIds?: Set<string>;
  onLeftProject?: () => void;
  onClose: () => void;
  onToast: (msg: string, isError?: boolean) => void;
}

export function ShareModal({
  open,
  project,
  canManage,
  currentUserId,
  allowGuestShare = true,
  onlineUserIds,
  onLeftProject,
  onClose,
  onToast,
}: ShareModalProps) {
  const [members, setMembers] = useState<ProjectMember[]>([]);
  const [links, setLinks] = useState<ShareLink[]>([]);
  const [inviteQuery, setInviteQuery] = useState('');
  const [selectedUser, setSelectedUser] = useState<UserSearchHit | null>(null);
  const [suggestions, setSuggestions] = useState<UserSearchHit[]>([]);
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [searchDone, setSearchDone] = useState(false);
  const [highlightIdx, setHighlightIdx] = useState(0);
  const [inviteRole, setInviteRole] = useState<ProjectRole>('editor');
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [busyRole, setBusyRole] = useState<ProjectRole | null>(null);
  const [inviteError, setInviteError] = useState<string | null>(null);
  const searchWrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open || !project) return;
    setInviteQuery('');
    setSelectedUser(null);
    setSuggestions([]);
    setDropdownOpen(false);
    setSearchDone(false);
    setInviteError(null);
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

  useEffect(() => {
    if (!dropdownOpen) return;
    const onOutside = (e: MouseEvent) => {
      if (searchWrapRef.current && !searchWrapRef.current.contains(e.target as Node)) {
        setDropdownOpen(false);
      }
    };
    window.addEventListener('mousedown', onOutside);
    return () => window.removeEventListener('mousedown', onOutside);
  }, [dropdownOpen]);

  useEffect(() => {
    if (!open || !project || !canManage || selectedUser || !dropdownOpen) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void api
        .searchUsers(inviteQuery, project.id)
        .then((hits) => {
          if (cancelled) return;
          setSuggestions(hits);
          setHighlightIdx(0);
          setSearchDone(true);
        })
        .catch(() => {
          if (cancelled) return;
          setSuggestions([]);
          setSearchDone(true);
        });
    }, 150);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [open, project, canManage, inviteQuery, selectedUser, dropdownOpen]);

  if (!open || !project) return null;

  const editLinks = links.filter((l) => l.role === 'editor');
  const viewLinks = links.filter((l) => l.role === 'viewer');
  const primaryEditLink = editLinks[0] ?? null;
  const primaryViewLink = viewLinks[0] ?? null;
  const extraLinks = [...editLinks.slice(1), ...viewLinks.slice(1)];

  const pickUser = (user: UserSearchHit) => {
    setSelectedUser(user);
    setInviteQuery(user.display_name);
    setDropdownOpen(false);
    setInviteError(null);
  };

  const handleInvite = async (e: React.FormEvent) => {
    e.preventDefault();
    setInviteError(null);
    if (!selectedUser && !inviteQuery.trim()) {
      setInviteError('Please enter a display name or email address.');
      return;
    }
    try {
      const target = selectedUser
        ? { user_id: selectedUser.id }
        : { query: inviteQuery.trim() };
      const updated = await api.addMember(project.id, target, inviteRole);
      setMembers(updated);
      setInviteQuery('');
      setSelectedUser(null);
      setSuggestions([]);
      setSearchDone(false);
      setDropdownOpen(false);
      onToast(inviteRole === 'editor' ? 'Invited collaborator to edit' : 'Invited collaborator to view');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to invite user';
      setInviteError(msg);
      onToast(msg, true);
    }
  };

  const handleUpdateRole = async (userId: string, nextRole: ProjectRole) => {
    try {
      const updated = await api.updateMemberRole(project.id, userId, nextRole);
      setMembers(updated);
      onToast(`Permission updated to ${nextRole === 'editor' ? 'Can edit' : 'View only'}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to update permission', true);
    }
  };

  const handleEnableLink = async (role: ProjectRole) => {
    setBusyRole(role);
    try {
      const created = await api.createShareLink(project.id, role);
      setLinks((prev) => [created, ...prev]);
      onToast(role === 'editor' ? 'Edit link enabled' : 'View-only link enabled');
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to create share link', true);
    } finally {
      setBusyRole(null);
    }
  };

  const handleRevokeLink = async (linkId: string) => {
    try {
      await api.revokeShareLink(project.id, linkId);
      setLinks((prev) => prev.filter((x) => x.id !== linkId));
      onToast('Share link turned off');
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to revoke share link', true);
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

  const renderLinkCard = (role: ProjectRole, link: ShareLink | null) => {
    const isEdit = role === 'editor';
    const url = link ? `${window.location.origin}/?share=${link.token}` : '';
    return (
      <div className="share-link-card">
        <div className="share-link-card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 7, fontWeight: 500, fontSize: 13 }}>
            {isEdit ? (
              <Pencil size={13} style={{ color: 'var(--accent-primary)' }} />
            ) : (
              <Eye size={13} style={{ color: 'var(--ink-muted)' }} />
            )}
            <span>{isEdit ? 'Anyone with this link can edit' : 'Anyone with this link can view'}</span>
          </div>
          {link ? (
            <button
              className="btn btn-ghost"
              style={{ height: 24, fontSize: 11.5, color: 'var(--status-error)' }}
              onClick={() => void handleRevokeLink(link.id)}
            >
              Turn off
            </button>
          ) : (
            <button
              className="btn btn-subtle"
              style={{ height: 26, fontSize: 12 }}
              disabled={busyRole === role}
              onClick={() => void handleEnableLink(role)}
            >
              <Link2 size={12} />
              <span>{isEdit ? 'Turn on edit link' : 'Turn on view link'}</span>
            </button>
          )}
        </div>
        {link && (
          <div className="share-link-url-row">
            <code className="share-url-preview" title={url}>
              {url}
            </code>
            <button
              className="btn btn-subtle"
              style={{ height: 28, padding: '0 10px', fontSize: 12 }}
              onClick={() => void copyShareUrl(link)}
            >
              {copiedId === link.id ? <Check size={13} /> : <Copy size={13} />}
              <span>{copiedId === link.id ? 'Copied' : 'Copy'}</span>
            </button>
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(580px, 100%)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <h2>Share “{project.name}”</h2>
          <button className="btn-icon" aria-label="Close" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {canManage && (
            <section>
              <h3 className="modal-section-title">Invite collaborator (name or email)</h3>
              <form className="inline-form" onSubmit={handleInvite}>
                <div className="invite-search-wrap" ref={searchWrapRef}>
                  {selectedUser ? (
                    <div className="invite-selected-chip">
                      <span
                        className="avatar-dot"
                        style={{ background: selectedUser.color, width: 20, height: 20, fontSize: 10 }}
                      >
                        {selectedUser.display_name.slice(0, 1).toUpperCase()}
                      </span>
                      <span className="invite-selected-name">{selectedUser.display_name}</span>
                      <span className="invite-selected-email">{selectedUser.email}</span>
                      <button
                        type="button"
                        className="btn-icon"
                        style={{ width: 20, height: 20, marginLeft: 'auto' }}
                        aria-label="Clear selected user"
                        onClick={() => {
                          setSelectedUser(null);
                          setInviteQuery('');
                          setSearchDone(false);
                          setDropdownOpen(true);
                        }}
                      >
                        <X size={12} />
                      </button>
                    </div>
                  ) : (
                    <>
                      <Search size={13} className="invite-search-icon" />
                      <input
                        className="field-input"
                        style={{ width: '100%', paddingLeft: 28 }}
                        type="text"
                        autoComplete="off"
                        placeholder="Search registered name or email..."
                        value={inviteQuery}
                        onFocus={() => setDropdownOpen(true)}
                        onChange={(e) => {
                          setInviteQuery(e.target.value);
                          setSelectedUser(null);
                          setInviteError(null);
                          setSearchDone(false);
                          setDropdownOpen(true);
                        }}
                        onKeyDown={(e) => {
                          if (!dropdownOpen) return;
                          if (e.key === 'ArrowDown' && suggestions.length > 0) {
                            e.preventDefault();
                            setHighlightIdx((i) => (i + 1) % suggestions.length);
                          } else if (e.key === 'ArrowUp' && suggestions.length > 0) {
                            e.preventDefault();
                            setHighlightIdx((i) => (i - 1 + suggestions.length) % suggestions.length);
                          } else if (e.key === 'Enter' && suggestions.length > 0) {
                            e.preventDefault();
                            pickUser(suggestions[Math.min(highlightIdx, suggestions.length - 1)]);
                          } else if (e.key === 'Escape') {
                            setDropdownOpen(false);
                          }
                        }}
                      />
                    </>
                  )}

                  {dropdownOpen && !selectedUser && (
                    <div className="invite-dropdown">
                      {suggestions.map((u, idx) => (
                        <button
                          key={u.id}
                          type="button"
                          className={`invite-option ${idx === highlightIdx ? 'highlighted' : ''}`}
                          onMouseEnter={() => setHighlightIdx(idx)}
                          onMouseDown={(e) => {
                            e.preventDefault();
                            pickUser(u);
                          }}
                        >
                          <span
                            className="avatar-dot"
                            style={{ background: u.color, width: 22, height: 22, fontSize: 10.5 }}
                          >
                            {u.display_name.slice(0, 1).toUpperCase()}
                          </span>
                          <span style={{ display: 'flex', flexDirection: 'column', minWidth: 0, textAlign: 'left' }}>
                            <span style={{ fontWeight: 500, fontSize: 12.5 }}>{u.display_name}</span>
                            <span style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{u.email}</span>
                          </span>
                        </button>
                      ))}
                      {searchDone && suggestions.length === 0 && (
                        <div className="invite-empty">
                          No registered account found — only users with an account can be invited.
                        </div>
                      )}
                    </div>
                  )}
                </div>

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
              {inviteError && (
                <div className="form-error" style={{ marginTop: 6 }}>
                  {inviteError}
                </div>
              )}
            </section>
          )}

          {canManage && (
            <section>
              <h3 className="modal-section-title">Link sharing</h3>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {renderLinkCard('editor', primaryEditLink)}
                {renderLinkCard('viewer', primaryViewLink)}
                {extraLinks.map((link) => (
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
                      title="Turn off link"
                      onClick={() => void handleRevokeLink(link.id)}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                ))}
              </div>
              {!allowGuestShare && (
                <p style={{ margin: '8px 0 0', fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  Recipients must sign in with an account issued by the administrator to join via these links.
                </p>
              )}
            </section>
          )}

          <section>
            <h3 className="modal-section-title">Collaborators</h3>
            <div className="project-list">
              {members.map((m) => {
                const isSelf = currentUserId !== undefined && m.user_id === currentUserId;
                const isOnline = isSelf || Boolean(onlineUserIds?.has(m.user_id));
                return (
                  <div key={m.user_id} className="member-row">
                    <span className="avatar-wrap">
                      <span className="avatar-dot" style={{ background: m.color }}>
                        {m.display_name.slice(0, 1).toUpperCase()}
                      </span>
                      {isOnline && <span className="member-online-dot" title="Online now" />}
                    </span>
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div style={{ fontWeight: 500, display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span>{m.display_name}</span>
                        {isSelf && <span className="tree-badge">You</span>}
                      </div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{m.email}</div>
                    </div>

                    {m.role === 'owner' ? (
                      <span className="tree-badge">owner</span>
                    ) : canManage ? (
                      <select
                        className="engine-select"
                        style={{ height: 26, fontSize: 12 }}
                        value={m.role}
                        onChange={(e) =>
                          void handleUpdateRole(m.user_id, e.target.value as ProjectRole)
                        }
                      >
                        <option value="editor">Can edit</option>
                        <option value="viewer">View only</option>
                      </select>
                    ) : (
                      <span className="tree-badge">
                        {m.role === 'editor' ? 'Can edit' : 'View only'}
                      </span>
                    )}

                    {canManage && m.role !== 'owner' && (
                      <button
                        className="btn-icon"
                        title="Remove collaborator"
                        onClick={async () => {
                          try {
                            await api.removeMember(project.id, m.user_id);
                            setMembers((prev) => prev.filter((x) => x.user_id !== m.user_id));
                            onToast(`Removed ${m.display_name}`);
                          } catch (err) {
                            onToast(err instanceof Error ? err.message : 'Failed to remove', true);
                          }
                        }}
                      >
                        <Trash2 size={13} />
                      </button>
                    )}

                    {!canManage && isSelf && (
                      <button
                        className="btn btn-subtle"
                        style={{ height: 26, padding: '0 8px', fontSize: 11.5 }}
                        onClick={async () => {
                          if (!window.confirm(`Leave "${project.name}"?`)) return;
                          try {
                            await api.removeMember(project.id, m.user_id);
                            onClose();
                            onLeftProject?.();
                          } catch (err) {
                            onToast(err instanceof Error ? err.message : 'Failed to leave project', true);
                          }
                        }}
                      >
                        <LogOut size={12} />
                        <span>Leave</span>
                      </button>
                    )}
                  </div>
                );
              })}
              {members.length === 0 && (
                <div className="empty-state-inline">No explicit collaborators yet.</div>
              )}
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
