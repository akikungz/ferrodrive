import { useEffect, useState } from 'react';
import { Cloud, KeyRound, Loader2, LogIn } from 'lucide-react';
import { api } from '../api';
import type { AuthMeResponse, AuthProvidersResponse } from '../types';

interface LoginViewProps {
  onSuccess: (auth: AuthMeResponse) => void;
}

export function LoginView({ onSuccess }: LoginViewProps) {
  const [providers, setProviders] = useState<AuthProvidersResponse | null>(null);
  const [selectedProviderId, setSelectedProviderId] = useState<string>('local');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .getAuthProviders()
      .then((res) => {
        setProviders(res);
        if (res.passwordProviders.length > 0) {
          setSelectedProviderId(res.passwordProviders[0].id);
        }
      })
      .catch(() => {
        setProviders({
          appName: 'Ferrodrive',
          passwordProviders: [{ id: 'local', kind: 'local', label: 'Local Account' }],
          ssoProviders: [],
          allowPublicShares: true,
          userIsolationMode: 'per_user',
        });
      });
  }, []);

  const handlePasswordLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError(null);
    try {
      const auth = await api.passwordLogin(selectedProviderId, username, password);
      onSuccess(auth);
    } catch (err: any) {
      setError(err?.message || 'Invalid credentials');
    } finally {
      setLoading(false);
    }
  };

  const appName = providers?.appName || 'Ferrodrive';
  const ssoList = providers?.ssoProviders || [];
  const pwList = providers?.passwordProviders || [];

  return (
    <div className="min-h-screen flex items-center justify-center p-4 bg-zinc-50 dark:bg-zinc-950">
      <div className="w-full max-w-sm rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xl p-7">
        <div className="flex flex-col items-center text-center mb-6">
          <div className="w-12 h-12 rounded-2xl bg-blue-600 text-white flex items-center justify-center shadow-md mb-3">
            <Cloud className="w-6 h-6" />
          </div>
          <h1 className="text-xl font-semibold tracking-tight">{appName}</h1>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1">
            Self-hosted lightweight file drive
          </p>
        </div>

        {!providers ? (
          <div className="flex items-center justify-center py-6 text-zinc-500 text-xs gap-2">
            <Loader2 className="w-4 h-4 animate-spin" />
            Loading sign-in options...
          </div>
        ) : (
          <div className="space-y-4">
            {/* OIDC SSO Buttons */}
            {ssoList.length > 0 && (
              <div className="space-y-2">
                {ssoList.map((sso) => (
                  <a
                    key={sso.id}
                    href={`/api/auth/oidc/${encodeURIComponent(sso.id)}/login`}
                    className="w-full h-10 rounded-xl bg-blue-600 hover:bg-blue-700 text-white text-sm font-medium flex items-center justify-center gap-2 shadow-sm transition-colors"
                  >
                    <LogIn className="w-4 h-4" />
                    <span className="truncate">{sso.label}</span>
                  </a>
                ))}
              </div>
            )}

            {ssoList.length > 0 && pwList.length > 0 && (
              <div className="relative flex items-center py-1">
                <div className="flex-1 border-t border-zinc-200 dark:border-zinc-800" />
                <span className="px-3 text-[11px] uppercase tracking-wide text-zinc-400">or</span>
                <div className="flex-1 border-t border-zinc-200 dark:border-zinc-800" />
              </div>
            )}

            {/* Password Form (LDAP / Local) */}
            {pwList.length > 0 && (
              <form onSubmit={handlePasswordLogin} className="space-y-3">
                {error && (
                  <div className="p-2.5 rounded-lg bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-xs text-red-600 dark:text-red-400">
                    {error}
                  </div>
                )}

                {pwList.length > 1 && (
                  <label className="block">
                    <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                      Sign in with
                    </span>
                    <select
                      value={selectedProviderId}
                      onChange={(e) => setSelectedProviderId(e.target.value)}
                      className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 focus:outline-none focus:border-blue-500"
                    >
                      {pwList.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.label} {p.kind === 'ldap' ? '(LDAP)' : ''}
                        </option>
                      ))}
                    </select>
                  </label>
                )}

                <label className="block">
                  <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                    Username
                  </span>
                  <input
                    type="text"
                    required
                    autoFocus={ssoList.length === 0}
                    autoComplete="username"
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    placeholder="admin"
                    className="mt-1 w-full h-10 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 focus:outline-none focus:border-blue-500"
                  />
                </label>

                <label className="block">
                  <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                    Password
                  </span>
                  <input
                    type="password"
                    required
                    autoComplete="current-password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    className="mt-1 w-full h-10 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 focus:outline-none focus:border-blue-500"
                  />
                </label>

                <button
                  type="submit"
                  disabled={loading}
                  className={`w-full h-10 rounded-xl text-sm font-medium flex items-center justify-center gap-2 transition-colors disabled:opacity-60 ${
                    ssoList.length > 0
                      ? 'border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800'
                      : 'bg-blue-600 hover:bg-blue-700 text-white'
                  }`}
                >
                  {loading ? (
                    <Loader2 className="w-4 h-4 animate-spin" />
                  ) : (
                    <KeyRound className="w-4 h-4" />
                  )}
                  Sign in
                </button>
              </form>
            )}

            {ssoList.length === 0 && pwList.length === 0 && (
              <div className="text-center text-xs text-red-500 py-4">
                No authentication providers are currently enabled.
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
