import { RefreshCw } from 'lucide-react';
import { formatDate } from '../../api';
import type { ActiveSessionDto } from '../../types';

interface AdminSessionsTabProps {
  sessions: ActiveSessionDto[];
  loadingSessions: boolean;
  loadSessions: () => Promise<void>;
  handleRevokeSession: (id: string) => Promise<void>;
}

export function AdminSessionsTab({
  sessions,
  loadingSessions,
  loadSessions,
  handleRevokeSession,
}: AdminSessionsTabProps) {
  return (
            <div className="space-y-3">
              <div className="flex items-center justify-between gap-2">
                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                  Active authenticated sessions across all users. Revoking a session signs that device out immediately.
                </p>
                <button
                  type="button"
                  onClick={() => void loadSessions()}
                  className="h-8 px-2.5 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${loadingSessions ? 'animate-spin' : ''}`} />
                  Refresh
                </button>
              </div>

              <div className="overflow-x-auto rounded-xl border border-zinc-200 dark:border-zinc-800">
                <table className="w-full text-xs">
                  <thead className="bg-zinc-50 dark:bg-zinc-950/50 border-b border-zinc-200 dark:border-zinc-800 text-zinc-500">
                    <tr className="text-left">
                      <th className="py-2.5 px-3">User</th>
                      <th className="py-2.5 px-3">IP</th>
                      <th className="py-2.5 px-3">Device / Browser</th>
                      <th className="py-2.5 px-3">Last Active</th>
                      <th className="py-2.5 px-3">Expires</th>
                      <th className="py-2.5 px-3 text-right">Action</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                    {sessions.length === 0 ? (
                      <tr>
                        <td colSpan={6} className="py-8 text-center text-zinc-500">
                          {loadingSessions ? 'Loading sessions...' : 'No active sessions found.'}
                        </td>
                      </tr>
                    ) : (
                      sessions.map((s) => (
                        <tr key={s.id}>
                          <td className="py-2.5 px-3 whitespace-nowrap">
                            <div className="font-medium text-zinc-900 dark:text-zinc-100">
                              {s.displayName}{' '}
                              {s.isCurrent && (
                                <span className="text-[10px] px-1.5 py-0.5 rounded bg-blue-100 text-blue-700 dark:bg-blue-950 dark:text-blue-300">
                                  current
                                </span>
                              )}
                            </div>
                            <div className="text-[11px] text-zinc-500">
                              {s.username} · {s.role}
                            </div>
                          </td>
                          <td className="py-2.5 px-3 font-mono text-zinc-600 dark:text-zinc-400 whitespace-nowrap">
                            {s.ipAddress || '—'}
                          </td>
                          <td
                            className="py-2.5 px-3 text-zinc-600 dark:text-zinc-400 max-w-[220px] truncate"
                            title={s.userAgent}
                          >
                            {s.userAgent || '—'}
                          </td>
                          <td className="py-2.5 px-3 text-zinc-500 whitespace-nowrap">
                            {formatDate(s.lastSeenAt || s.createdAt)}
                          </td>
                          <td className="py-2.5 px-3 text-zinc-500 whitespace-nowrap">
                            {formatDate(s.expiresAt)}
                          </td>
                          <td className="py-2.5 px-3 text-right whitespace-nowrap">
                            <button
                              type="button"
                              disabled={s.isCurrent}
                              onClick={() => void handleRevokeSession(s.id)}
                              className="h-7 px-2.5 rounded-md text-[11px] font-medium border border-red-300 dark:border-red-900 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/30 disabled:opacity-40 disabled:cursor-not-allowed"
                            >
                              Revoke
                            </button>
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </div>

  );
}
