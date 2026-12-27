import { useCallback, useEffect, useState } from 'react';
import {
  Ban,
  CheckCircle2,
  Copy,
  KeyRound,
  LogOut,
  RefreshCw,
  ShieldCheck,
  Trash2,
  UserPlus,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import type { AdminUserSummary, AdminUsersResponse, User } from '../api/types';

interface AdminPanelProps {
  open: boolean;
  currentUser: User | null;
  onClose: () => void;
  onToast: (text: string, isError?: boolean) => void;
}

function generateStrongPassword(length = 16): string {
  const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789!@#$%^*';
  const bytes = new Uint8Array(length);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => alphabet[b % alphabet.length]).join('');
}

export function AdminPanel({ open, currentUser, onClose, onToast }: AdminPanelProps) {
  const [data, setData] = useState<AdminUsersResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [email, setEmail] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState(() => generateStrongPassword());
  const [isAdmin, setIsAdmin] = useState(false);
  const [creating, setCreating] = useState(false);
  const [issuedBanner, setIssuedBanner] = useState<{
    email: string;
    password: string;
    label: string;
  } | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.adminListUsers();
      setData(res);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to load admin data', true);
    } finally {
      setLoading(false);
    }
  }, [onToast]);

  useEffect(() => {
    if (open && currentUser?.is_admin) {
      void load();
    }
  }, [open, currentUser?.is_admin, load]);

  if (!open || !currentUser?.is_admin) return null;

  const copyCredentials = async (targetEmail: string, targetPassword: string) => {
    const text = `FerroTeX: ${window.location.origin}\nEmail: ${targetEmail}\nPassword: ${targetPassword}`;
    try {
      await navigator.clipboard.writeText(text);
      onToast('Copied login credentials to clipboard');
    } catch {
      onToast('Could not copy automatically — please copy manually', true);
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!email.trim() || !displayName.trim() || password.length < 6) return;
    setCreating(true);
    try {
      const createdEmail = email.trim().toLowerCase();
      const createdPassword = password;
      await api.adminCreateUser({
        email: createdEmail,
        display_name: displayName.trim(),
        password: createdPassword,
        is_admin: isAdmin,
      });
      setIssuedBanner({
        email: createdEmail,
        password: createdPassword,
        label: 'Account created',
      });
      setEmail('');
      setDisplayName('');
      setPassword(generateStrongPassword());
      setIsAdmin(false);
      await load();
      onToast(`Created account ${createdEmail}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to create account', true);
    } finally {
      setCreating(false);
    }
  };

  const handleResetPassword = async (user: AdminUserSummary) => {
    const nextPassword = generateStrongPassword();
    if (
      !window.confirm(
        `Reset password for ${user.email} and revoke all of their active sessions?`,
      )
    ) {
      return;
    }
    try {
      await api.adminUpdateUser(user.id, { password: nextPassword, revoke_sessions: true });
      setIssuedBanner({
        email: user.email,
        password: nextPassword,
        label: 'Password reset (old sessions revoked)',
      });
      await load();
      onToast(`Reset password for ${user.email}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to reset password', true);
    }
  };

  const handleRevoke = async (user: AdminUserSummary) => {
    try {
      await api.adminUpdateUser(user.id, { revoke_sessions: true });
      onToast(`Revoked active sessions for ${user.email}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to revoke sessions', true);
    }
  };

  const handleToggleDisable = async (user: AdminUserSummary) => {
    try {
      await api.adminUpdateUser(user.id, { disabled: !user.disabled });
      await load();
      onToast(user.disabled ? `Enabled ${user.email}` : `Disabled ${user.email}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to update account', true);
    }
  };

  const handleDelete = async (user: AdminUserSummary) => {
    if (!window.confirm(`Permanently delete account ${user.email}?`)) return;
    try {
      await api.adminDeleteUser(user.id);
      await load();
      onToast(`Deleted ${user.email}`);
    } catch (err) {
      onToast(err instanceof Error ? err.message : 'Failed to delete account', true);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(780px, 100%)', maxHeight: '88vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <ShieldCheck size={17} />
            <h2>Admin Panel — User Management</h2>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <button
              className="btn-icon"
              title="Refresh"
              aria-label="Refresh"
              disabled={loading}
              onClick={() => void load()}
            >
              <RefreshCw size={14} className={loading ? 'spin' : ''} />
            </button>
            <button className="btn-icon" aria-label="Close" onClick={onClose}>
              <X size={16} />
            </button>
          </div>
        </div>

        <div className="modal-body" style={{ gap: 18 }}>
          {data && (
            <div className="toolchain-grid" style={{ gridTemplateColumns: 'repeat(3, minmax(0, 1fr))' }}>
              <div className="toolchain-item">
                <span>Users</span>
                <strong>{data.stats.total_users}</strong>
              </div>
              <div className="toolchain-item">
                <span>Active CRDT rooms</span>
                <strong>{data.stats.active_ws_rooms}</strong>
              </div>
              <div className="toolchain-item">
                <span>Compile slots</span>
                <strong>
                  {data.stats.available_compile_slots} / {data.stats.max_concurrent_compiles}
                </strong>
              </div>
            </div>
          )}

          {issuedBanner && (
            <div
              style={{
                border: '1px solid var(--accent, #1F6E58)',
                borderRadius: 8,
                padding: '10px 12px',
                background: 'var(--bg-subtle, rgba(31, 110, 88, 0.08))',
                display: 'flex',
                flexDirection: 'column',
                gap: 6,
                fontSize: 12.5,
              }}
            >
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <strong>{issuedBanner.label}</strong>
                <div style={{ display: 'flex', gap: 6 }}>
                  <button
                    type="button"
                    className="btn btn-subtle"
                    onClick={() => void copyCredentials(issuedBanner.email, issuedBanner.password)}
                  >
                    <Copy size={13} />
                    <span>Copy credentials</span>
                  </button>
                  <button
                    type="button"
                    className="btn-icon"
                    aria-label="Dismiss"
                    onClick={() => setIssuedBanner(null)}
                  >
                    <X size={13} />
                  </button>
                </div>
              </div>
              <div style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>
                Email: {issuedBanner.email} · Password: {issuedBanner.password}
              </div>
            </div>
          )}

          <section>
            <h3 className="modal-section-title">Provision new account</h3>
            <form className="create-form" onSubmit={handleCreate}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                <input
                  className="field-input"
                  type="email"
                  placeholder="Email (e.g. student@cic-lab.io.vn)"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  required
                />
                <input
                  className="field-input"
                  placeholder="Display name"
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  required
                />
              </div>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <input
                  className="field-input"
                  style={{ flex: 1, fontFamily: 'var(--font-mono)', fontSize: 12 }}
                  placeholder="Password (min 6 characters)"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  required
                  minLength={6}
                />
                <button
                  type="button"
                  className="btn btn-subtle"
                  onClick={() => setPassword(generateStrongPassword())}
                >
                  <KeyRound size={13} />
                  <span>Generate</span>
                </button>
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5 }}>
                  <input
                    type="checkbox"
                    checked={isAdmin}
                    onChange={(e) => setIsAdmin(e.target.checked)}
                  />
                  <span>Grant Admin privileges</span>
                </label>
                <button type="submit" className="btn btn-primary" disabled={creating}>
                  <UserPlus size={14} />
                  <span>{creating ? 'Creating...' : 'Create account'}</span>
                </button>
              </div>
            </form>
          </section>

          <section>
            <h3 className="modal-section-title">Accounts ({data?.users.length ?? 0})</h3>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6, overflowX: 'auto' }}>
              {(data?.users ?? []).map((u) => {
                const isSelf = u.id === currentUser.id;
                return (
                  <div
                    key={u.id}
                    className="project-row"
                    style={{ opacity: u.disabled ? 0.6 : 1, gap: 10 }}
                  >
                    <span className="avatar-dot" style={{ background: u.color, flexShrink: 0 }}>
                      {u.display_name.slice(0, 1).toUpperCase()}
                    </span>
                    <div className="project-row-meta" style={{ cursor: 'default' }}>
                      <div className="project-row-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span>{u.display_name}</span>
                        <span className="tree-badge" style={{ fontSize: 10 }}>
                          {u.is_admin ? 'Admin' : 'User'}
                        </span>
                        {u.disabled && (
                          <span
                            className="toolchain-status missing"
                            style={{ fontSize: 10, padding: '1px 6px' }}
                          >
                            disabled
                          </span>
                        )}
                      </div>
                      <div className="project-row-sub">
                        {u.email} · {u.project_count} project{u.project_count === 1 ? '' : 's'}
                      </div>
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                      <button
                        className="btn-icon"
                        title="Reset password & revoke sessions"
                        onClick={() => void handleResetPassword(u)}
                      >
                        <KeyRound size={14} />
                      </button>
                      <button
                        className="btn-icon"
                        title="Revoke active sessions"
                        onClick={() => void handleRevoke(u)}
                      >
                        <LogOut size={14} />
                      </button>
                      {!isSelf && (
                        <>
                          <button
                            className="btn-icon"
                            title={u.disabled ? 'Enable account' : 'Disable account'}
                            onClick={() => void handleToggleDisable(u)}
                          >
                            {u.disabled ? <CheckCircle2 size={14} /> : <Ban size={14} />}
                          </button>
                          <button
                            className="btn-icon"
                            title="Delete account"
                            onClick={() => void handleDelete(u)}
                          >
                            <Trash2 size={14} />
                          </button>
                        </>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
