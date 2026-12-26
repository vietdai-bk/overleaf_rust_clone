import { useState } from 'react';
import { LogOut, UserRound, X } from 'lucide-react';
import type { User } from '../api/types';

interface AuthModalProps {
  open: boolean;
  currentUser: User | null;
  authRequired: boolean;
  pendingShareToken?: string | null;
  onClose: () => void;
  onLogin: (email: string, password: string) => Promise<void>;
  onRegister: (email: string, displayName: string, password: string) => Promise<void>;
  onGuestJoin?: (displayName: string) => Promise<void>;
  onLogout: () => void;
}

export function AuthModal({
  open,
  currentUser,
  authRequired,
  pendingShareToken,
  onClose,
  onLogin,
  onRegister,
  onGuestJoin,
  onLogout,
}: AuthModalProps) {
  const [mode, setMode] = useState<'login' | 'register' | 'guest'>(
    pendingShareToken ? 'guest' : 'login',
  );
  const [email, setEmail] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  if (!open) return null;

  const isSignedInAccount = currentUser && !currentUser.is_guest && currentUser.id !== 'local-user';

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      if (mode === 'guest' && onGuestJoin) {
        await onGuestJoin(displayName.trim() || 'Guest');
      } else if (mode === 'login') {
        await onLogin(email, password);
      } else {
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

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" style={{ width: 'min(420px, 100%)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{pendingShareToken ? 'Join shared project' : 'Account'}</h2>
          <button className="btn-icon" aria-label="Close" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {currentUser && !pendingShareToken && (
            <div className="account-summary">
              <span className="avatar-dot" style={{ background: currentUser.color }}>
                {currentUser.display_name.slice(0, 1).toUpperCase()}
              </span>
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ fontWeight: 600 }}>{currentUser.display_name}</div>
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
                    onClose();
                  }}
                >
                  <LogOut size={13} />
                  <span>Sign out</span>
                </button>
              )}
            </div>
          )}

          {!isSignedInAccount && (
            <>
              <div className="auth-tabs">
                {pendingShareToken && (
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
                <button
                  type="button"
                  className={`logs-tab ${mode === 'register' ? 'active' : ''}`}
                  onClick={() => setMode('register')}
                >
                  Create account
                </button>
              </div>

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
                      placeholder="Password (min 6 characters)"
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

                {!authRequired && !pendingShareToken && (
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
