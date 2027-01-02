import { useEffect, useState } from 'react';
import { KeyRound, LogOut, ShieldCheck, UserRound, X } from 'lucide-react';
import type { ShareLinkInfo, User } from '../api/types';

interface AuthModalProps {
  open: boolean;
  currentUser: User | null;
  authRequired: boolean;
  allowRegister?: boolean;
  allowGuestShare?: boolean;
  pendingShareToken?: string | null;
  pendingShareInfo?: ShareLinkInfo | null;
  onClose: () => void;
  onLogin: (email: string, password: string) => Promise<void>;
  onRegister: (email: string, displayName: string, password: string) => Promise<void>;
  onGuestJoin?: (displayName: string) => Promise<void>;
  onChangePassword?: (currentPassword: string, newPassword: string) => Promise<void>;
  onOpenAdmin?: () => void;
  onLogout: () => void;
}

export function AuthModal({
  open,
  currentUser,
  authRequired,
  allowRegister = true,
  allowGuestShare = true,
  pendingShareToken,
  pendingShareInfo,
  onClose,
  onLogin,
  onRegister,
  onGuestJoin,
  onChangePassword,
  onOpenAdmin,
  onLogout,
}: AuthModalProps) {
  const canGuest = Boolean(pendingShareToken && allowGuestShare && onGuestJoin);
  const [mode, setMode] = useState<'login' | 'register' | 'guest'>(
    canGuest ? 'guest' : 'login',
  );
  const [email, setEmail] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const [showPwdForm, setShowPwdForm] = useState(false);
  const [currPwd, setCurrPwd] = useState('');
  const [nextPwd, setNextPwd] = useState('');
  const [pwdMsg, setPwdMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setPwdMsg(null);
    setShowPwdForm(false);
    setCurrPwd('');
    setNextPwd('');
    if (!currentUser) {
      setEmail('');
      setPassword('');
      setDisplayName('');
    }
    if (canGuest) setMode('guest');
    else if (!allowRegister && mode === 'register') setMode('login');
  }, [open, currentUser, canGuest, allowRegister, mode]);

  if (!open) return null;

  const isSignedInAccount = Boolean(
    currentUser && !currentUser.is_guest && currentUser.id !== 'local-user',
  );
  const mustSignIn = authRequired && !currentUser;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      if (mode === 'guest' && onGuestJoin && allowGuestShare) {
        await onGuestJoin(displayName.trim() || 'Guest');
      } else if (mode === 'login') {
        await onLogin(email, password);
      } else if (allowRegister) {
        await onRegister(email, displayName, password);
      }
      setPassword('');
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Authentication failed');
    } finally {
      setBusy(false);
    }
  };

  const handleChangePassword = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!onChangePassword) return;
    setError(null);
    setPwdMsg(null);
    setBusy(true);
    try {
      await onChangePassword(currPwd, nextPwd);
      setCurrPwd('');
      setNextPwd('');
      setPwdMsg('Password updated. Other sessions have been revoked.');
      setShowPwdForm(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to change password');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      onClick={() => {
        if (!mustSignIn) onClose();
      }}
    >
      <div
        className="modal-card"
        style={{ width: 'min(420px, 100%)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <h2>{pendingShareToken ? 'Join shared project' : 'Account'}</h2>
          {!mustSignIn && (
            <button className="btn-icon" aria-label="Close" onClick={onClose}>
              <X size={16} />
            </button>
          )}
        </div>

        <div className="modal-body">
          {pendingShareToken && pendingShareInfo && (
            <div className="invite-banner">
              You&apos;re invited to{' '}
              <strong>{pendingShareInfo.role === 'editor' ? 'edit' : 'view'}</strong>{' '}
              “{pendingShareInfo.project_name}”.
            </div>
          )}

          {currentUser && !pendingShareToken && (
            <div className="account-summary">
              <span className="avatar-dot" style={{ background: currentUser.color }}>
                {currentUser.display_name.slice(0, 1).toUpperCase()}
              </span>
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 6 }}>
                  <span>{currentUser.display_name}</span>
                  {currentUser.is_admin && (
                    <span className="tree-badge" style={{ fontSize: 10 }}>
                      Admin
                    </span>
                  )}
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                  {currentUser.is_guest
                    ? 'Guest collaborator'
                    : currentUser.id === 'local-user'
                      ? 'Local mode (no password required)'
                      : currentUser.email}
                </div>
              </div>
              {(isSignedInAccount || currentUser.is_guest) && (
                <button
                  className="btn btn-subtle"
                  onClick={() => {
                    onLogout();
                    if (!authRequired) onClose();
                  }}
                >
                  <LogOut size={13} />
                  <span>Sign out</span>
                </button>
              )}
            </div>
          )}

          {isSignedInAccount && !pendingShareToken && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                {onChangePassword && (
                  <button
                    type="button"
                    className="btn btn-subtle"
                    onClick={() => {
                      setShowPwdForm((v) => !v);
                      setError(null);
                      setPwdMsg(null);
                    }}
                  >
                    <KeyRound size={13} />
                    <span>Change password</span>
                  </button>
                )}
                {currentUser?.is_admin && onOpenAdmin && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => {
                      onClose();
                      onOpenAdmin();
                    }}
                  >
                    <ShieldCheck size={13} />
                    <span>Admin Panel</span>
                  </button>
                )}
              </div>

              {pwdMsg && (
                <div style={{ fontSize: 12, color: 'var(--accent, #1F6E58)' }}>{pwdMsg}</div>
              )}

              {showPwdForm && (
                <form className="create-form" onSubmit={handleChangePassword}>
                  <input
                    className="field-input"
                    type="password"
                    placeholder="Current password"
                    value={currPwd}
                    onChange={(e) => setCurrPwd(e.target.value)}
                    required
                  />
                  <input
                    className="field-input"
                    type="password"
                    placeholder="New password (min 6 characters)"
                    value={nextPwd}
                    onChange={(e) => setNextPwd(e.target.value)}
                    required
                    minLength={6}
                  />
                  {error && <div className="form-error">{error}</div>}
                  <button type="submit" className="btn btn-primary" disabled={busy}>
                    <span>{busy ? 'Saving...' : 'Update password'}</span>
                  </button>
                </form>
              )}
            </div>
          )}

          {!isSignedInAccount && (
            <>
              {(canGuest || allowRegister) && (
                <div className="auth-tabs">
                  {canGuest && (
                    <button
                      type="button"
                      className={`logs-tab ${mode === 'guest' ? 'active' : ''}`}
                      onClick={() => setMode('guest')}
                    >
                      Join as guest
                    </button>
                  )}
                  <button
                    type="button"
                    className={`logs-tab ${mode === 'login' ? 'active' : ''}`}
                    onClick={() => setMode('login')}
                  >
                    Sign in
                  </button>
                  {allowRegister && (
                    <button
                      type="button"
                      className={`logs-tab ${mode === 'register' ? 'active' : ''}`}
                      onClick={() => setMode('register')}
                    >
                      Create account
                    </button>
                  )}
                </div>
              )}

              <form className="create-form" onSubmit={handleSubmit}>
                {(mode === 'register' || mode === 'guest') && (
                  <input
                    className="field-input"
                    placeholder="Display name"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    required
                  />
                )}
                {mode !== 'guest' && (
                  <>
                    <input
                      className="field-input"
                      type="email"
                      placeholder="Email address"
                      value={email}
                      onChange={(e) => setEmail(e.target.value)}
                      required
                    />
                    <input
                      className="field-input"
                      type="password"
                      placeholder="Password"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      required
                      minLength={6}
                    />
                  </>
                )}

                {error && <div className="form-error">{error}</div>}

                <button type="submit" className="btn btn-primary" disabled={busy}>
                  <UserRound size={14} />
                  <span>
                    {busy
                      ? 'Please wait...'
                      : mode === 'guest'
                        ? 'Join project'
                        : mode === 'login'
                          ? 'Sign in'
                          : 'Create account'}
                  </span>
                </button>

                {!allowRegister && mode === 'login' && (
                  <p style={{ margin: 0, fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    Accounts are created by an administrator. Public registration is disabled.
                  </p>
                )}
                {!authRequired && allowRegister && !pendingShareToken && (
                  <p style={{ margin: 0, fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    Creating an account enables collaborator invites and attributed history.
                  </p>
                )}
              </form>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
