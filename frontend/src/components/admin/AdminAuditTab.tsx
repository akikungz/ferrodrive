import { RefreshCw } from 'lucide-react';
import { formatDate } from '../../api';
import type { AuditLogEntryDto } from '../../types';

interface AdminAuditTabProps {
  auditLogs: AuditLogEntryDto[];
  loadingAudit: boolean;
  auditAction: string;
  setAuditAction: (v: string) => void;
  auditQuery: string;
  setAuditQuery: (v: string) => void;
  loadAuditLogs: (action?: string, q?: string) => Promise<void>;
}

export function AdminAuditTab({
  auditLogs,
  loadingAudit,
  auditAction,
  setAuditAction,
  auditQuery,
  setAuditQuery,
  loadAuditLogs,
}: AdminAuditTabProps) {
  return (
            <div className="space-y-3">
              <div className="flex items-center gap-2 flex-wrap">
                <select
                  value={auditAction}
                  onChange={(e) => {
                    const next = e.target.value;
                    setAuditAction(next);
                    void loadAuditLogs(next, auditQuery);
                  }}
                  aria-label="Filter audit action"
                  className="h-8 px-2.5 text-xs rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                >
                  <option value="all">All actions</option>
                  <option value="auth.">Auth (auth.*)</option>
                  <option value="admin.">Admin (admin.*)</option>
                  <option value="share.">Shares (share.*)</option>
                  <option value="grant.">Grants (grant.*)</option>
                  <option value="files.">Files (files.*)</option>
                  <option value="trash.">Trash (trash.*)</option>
                  <option value="webdav.">WebDAV (webdav.*)</option>
                </select>
                <input
                  type="text"
                  value={auditQuery}
                  onChange={(e) => setAuditQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void loadAuditLogs(auditAction, auditQuery);
                  }}
                  placeholder="Search actor, target, or detail..."
                  className="h-8 px-2.5 text-xs flex-1 min-w-[180px] rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
                <button
                  type="button"
                  onClick={() => void loadAuditLogs(auditAction, auditQuery)}
                  className="h-8 px-2.5 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${loadingAudit ? 'animate-spin' : ''}`} />
                  Refresh
                </button>
              </div>

              <div className="overflow-x-auto rounded-xl border border-zinc-200 dark:border-zinc-800">
                <table className="w-full text-xs">
                  <thead className="bg-zinc-50 dark:bg-zinc-950/50 border-b border-zinc-200 dark:border-zinc-800 text-zinc-500">
                    <tr className="text-left">
                      <th className="py-2.5 px-3">Time</th>
                      <th className="py-2.5 px-3">Actor</th>
                      <th className="py-2.5 px-3">Action</th>
                      <th className="py-2.5 px-3">Target</th>
                      <th className="py-2.5 px-3">Detail</th>
                      <th className="py-2.5 px-3">IP</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                    {auditLogs.length === 0 ? (
                      <tr>
                        <td colSpan={6} className="py-8 text-center text-zinc-500">
                          {loadingAudit ? 'Loading audit logs...' : 'No matching audit events.'}
                        </td>
                      </tr>
                    ) : (
                      auditLogs.map((l) => (
                        <tr key={l.id}>
                          <td className="py-2 px-3 text-zinc-500 whitespace-nowrap">
                            {formatDate(l.createdAt)}
                          </td>
                          <td className="py-2 px-3 font-medium whitespace-nowrap">
                            {l.actorUsername}
                          </td>
                          <td className="py-2 px-3 whitespace-nowrap">
                            <span className="px-1.5 py-0.5 rounded font-mono text-[10px] bg-zinc-100 dark:bg-zinc-800 text-zinc-700 dark:text-zinc-300">
                              {l.action}
                            </span>
                          </td>
                          <td className="py-2 px-3 font-mono text-zinc-600 dark:text-zinc-400 max-w-[160px] truncate" title={l.target}>
                            {l.target || '—'}
                          </td>
                          <td className="py-2 px-3 text-zinc-600 dark:text-zinc-400 max-w-[220px] truncate" title={l.detail}>
                            {l.detail || '—'}
                          </td>
                          <td className="py-2 px-3 font-mono text-zinc-500 whitespace-nowrap">
                            {l.ipAddress || '—'}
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
