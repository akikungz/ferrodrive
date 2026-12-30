import { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  Loader2,
  LogOut,
  Monitor,
  Trash2,
  X,
} from 'lucide-react';
import { api, formatDate } from '../api';
import type { UserSessionDto } from '../types';

interface UserSessionsModalProps {
  onClose: () => void;
  onNotify: (type: 'success' | 'error' | 'info', msg: string) => void;
}

export function UserSessionsModal({ onClose, onNotify }: UserSessionsModalProps) {
  const [sessions, setSessions] = useState<UserSessionDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [revokingId, setRevokingId] = useState<string | null>(null);
  const [revokingOthers, setRevokingOthers] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.listMySessions();
      setSessions(res.sessions);
    } catch (err) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to load active sessions');
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const otherCount = sessions.filter((s) => !s.isCurrent).length;

  const handleRevoke = async (session: UserSessionDto) => {
    setRevokingId(session.id);
    try {
      await api.revokeMySession(session.id);
      setSessions((prev) => prev.filter((s) => s.id !== session.id));
      onNotify('success', 'Session revoked');
    } catch (err) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to revoke session');
    } finally {
      setRevokingId(null);
    }
  };

  const handleRevokeOthers = async () => {
    setRevokingOthers(true);
    try {
      const res = await api.revokeOtherMySessions();
      setSessions((prev) => prev.filter((s) => s.isCurrent));
      onNotify(
        'success',
        res.revoked === 1
          ? 'Signed out 1 other device'
          : `Signed out ${res.revoked} other devices`
      );
    } catch (err) {
      onNotify('error', err instanceof Error ? err.message : 'Failed to sign out other devices');
    } finally {
      setRevokingOthers(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl max-h-[90vh] flex flex-col rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-4 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <span className="w-8 h-8 rounded-lg bg-blue-100 dark:bg-blue-950/60 text-blue-600 dark:text-blue-400 flex items-center justify-center shrink-0">
              <Activity className="w-4 h-4" />
            </span>
            <div className="min-w-0">
              <h2 className="text-base font-semibold truncate">Active Sessions</h2>
              <p className="text-xs text-zinc-500 dark:text-zinc-400 truncate">
                Devices currently signed in to your account
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
            aria-label="Close"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-4">
          <div className="flex items-center justify-between gap-3">
            <div className="text-xs font-medium text-zinc-600 dark:text-zinc-300">
              Signed-in devices ({sessions.length})
            </div>
            {otherCount > 0 && (
              <button
                type="button"
                onClick={() => void handleRevokeOthers()}
                disabled={revokingOthers}
                className="h-8 px-3 rounded-lg border border-red-200 dark:border-red-900/60 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 disabled:opacity-50 text-xs font-medium flex items-center gap-1.5 shrink-0"
              >
                {revokingOthers ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                ) : (
                  <LogOut className="w-3.5 h-3.5" />
                )}
                Sign out other devices
              </button>
            )}
          </div>

          {loading ? (
            <div className="py-8 flex items-center justify-center text-zinc-500 text-sm gap-2">
              <Loader2 className="w-4 h-4 animate-spin" />
              Loading...
            </div>
          ) : sessions.length === 0 ? (
            <div className="py-8 text-center rounded-xl border border-dashed border-zinc-200 dark:border-zinc-800 text-xs text-zinc-500 dark:text-zinc-400">
              No active sessions found.
            </div>
          ) : (
            <div className="divide-y divide-zinc-200 dark:divide-zinc-800 rounded-xl border border-zinc-200 dark:border-zinc-800 overflow-hidden">
              {sessions.map((s) => (
                <div
                  key={s.id}
                  className="px-3.5 py-3 flex items-center justify-between gap-3 bg-white dark:bg-zinc-900"
                >
                  <div className="min-w-0 flex items-start gap-2.5">
                    <Monitor className="w-4 h-4 text-zinc-400 shrink-0 mt-0.5" />
                    <div className="min-w-0">
                      <div className="flex items-center gap-2 min-w-0">
                        <span className="text-sm font-medium truncate">
                          {s.userAgent || 'Unknown device'}
                        </span>
                        {s.isCurrent && (
                          <span className="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-medium uppercase tracking-wide bg-emerald-100 dark:bg-emerald-950/60 text-emerald-700 dark:text-emerald-300 shrink-0">
                            current
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] text-zinc-500 dark:text-zinc-400 flex flex-wrap items-center gap-x-2 mt-0.5">
                        <span className="font-mono">{s.ipAddress || 'Unknown IP'}</span>
                        <span>Last active {formatDate(s.lastSeenAt || s.createdAt)}</span>
                        <span>Expires {formatDate(s.expiresAt)}</span>
                      </div>
                    </div>
                  </div>
                  {!s.isCurrent && (
                    <button
                      type="button"
                      onClick={() => void handleRevoke(s)}
                      disabled={revokingId === s.id}
                      className="h-8 px-2.5 rounded-lg border border-red-200 dark:border-red-900/60 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 disabled:opacity-50 text-xs font-medium flex items-center gap-1 shrink-0"
                    >
                      {revokingId === s.id ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Trash2 className="w-3.5 h-3.5" />
                      )}
                      Revoke
                    </button>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
