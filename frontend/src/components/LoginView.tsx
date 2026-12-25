import { useState } from 'react';
import { Cloud, KeyRound, Loader2, LogIn } from 'lucide-react';
import { api } from '../api';
import type { AuthMeResponse, AuthMode } from '../types';

interface LoginViewProps {
  mode: AuthMode;
  onSuccess: (auth: AuthMeResponse) => void;
}

export function LoginView({ mode, onSuccess }: LoginViewProps) {
  const [username, setUsername] = useState('admin');
  const [password, setPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleLocalLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError(null);
    try {
      const auth = await api.localLogin(username, password);
      onSuccess(auth);
    } catch (err: any) {
      setError(err?.message || 'Invalid credentials');
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="min-h-screen flex items-center justify-center p-4 bg-zinc-50 dark:bg-zinc-950">
      <div className="w-full max-w-sm rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xl p-7">
        <div className="flex flex-col items-center text-center mb-6">
          <div className="w-12 h-12 rounded-2xl bg-blue-600 text-white flex items-center justify-center shadow-md mb-3">
            <Cloud className="w-6 h-6" />
          </div>
          <h1 className="text-xl font-semibold tracking-tight">MyDrive</h1>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1">
            Self-hosted lightweight file drive
          </p>
        </div>

        {mode.oidcEnabled && (
          <a
            href="/api/auth/login"
            className="w-full h-11 rounded-xl bg-blue-600 hover:bg-blue-700 text-white text-sm font-medium flex items-center justify-center gap-2 shadow-sm transition-colors"
          >
            <LogIn className="w-4 h-4" />
            Sign in with SSO (OIDC)
          </a>
        )}

        {mode.localEnabled && (
          <form onSubmit={handleLocalLogin} className="space-y-3.5">
            {error && (
              <div className="p-2.5 rounded-lg bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-xs text-red-600 dark:text-red-400">
                {error}
              </div>
            )}
            <label className="block">
              <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                Username
              </span>
              <input
                type="text"
                required
                autoFocus
                autoComplete="username"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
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
              className="w-full h-10 rounded-xl bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center justify-center gap-2 transition-colors"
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
      </div>
    </div>
  );
}
