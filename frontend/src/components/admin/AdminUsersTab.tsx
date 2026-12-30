import { useEffect, useState } from 'react';
import { AlertTriangle, KeyRound, Loader2, Trash2, UserPlus } from 'lucide-react';
import { formatBytes } from '../../api';
import type { AdminUserDto } from '../../types';

interface AdminUsersTabProps {
  users: AdminUserDto[];
  currentUserId: string;
  onCreateUser: (payload: {
    username: string;
    displayName: string;
    email: string;
    password: string;
    role: 'user' | 'admin';
    quotaGb: string;
  }) => Promise<boolean>;
  creatingUser: boolean;
  handleUpdateUser: (
    id: string,
    patch: {
      role?: 'admin' | 'user';
      disabled?: boolean;
      newPassword?: string;
      revokeAppPasswords?: boolean;
      quotaBytes?: number | null;
      clearQuota?: boolean;
    }
  ) => Promise<void>;
  handleDeleteUser: (u: AdminUserDto, deleteFiles: boolean) => Promise<void>;
  onNotify: (type: 'success' | 'error', msg: string) => void;
}

export function AdminUsersTab({
  users,
  currentUserId,
  onCreateUser,
  creatingUser,
  handleUpdateUser,
  handleDeleteUser,
  onNotify,
}: AdminUsersTabProps) {
  const [showNewUser, setShowNewUser] = useState(false);
  const [newUser, setNewUser] = useState({
    username: '',
    displayName: '',
    email: '',
    password: '',
    role: 'user' as 'user' | 'admin',
    quotaGb: '',
  });
  const [editingQuotaUserId, setEditingQuotaUserId] = useState<string | null>(null);
  const [quotaMode, setQuotaMode] = useState<'default' | 'unlimited' | 'custom'>('default');
  const [quotaValue, setQuotaValue] = useState('1');
  const [quotaUnit, setQuotaUnit] = useState<'MB' | 'GB'>('GB');
  const [resettingPwUserId, setResettingPwUserId] = useState<string | null>(null);
  const [resetPwValue, setResetPwValue] = useState('');
  const [resetRevokeAppPasswords, setResetRevokeAppPasswords] = useState(false);

  const [deletingUser, setDeletingUser] = useState<AdminUserDto | null>(null);
  const [deleteFiles, setDeleteFiles] = useState(false);
  const [confirmUsername, setConfirmUsername] = useState('');
  const [isDeleting, setIsDeleting] = useState(false);

  useEffect(() => {
    if (!deletingUser) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !isDeleting) {
        setDeletingUser(null);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [deletingUser, isDeleting]);

  const handleCreateUser = async (e: React.FormEvent) => {
    e.preventDefault();
    const ok = await onCreateUser(newUser);
    if (ok) {
      setNewUser({
        username: '',
        displayName: '',
        email: '',
        password: '',
        role: 'user',
        quotaGb: '',
      });
      setShowNewUser(false);
    }
  };

  return (
            <div className="space-y-4">
              <div className="flex items-center justify-between gap-2">
                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                  Every user owns an isolated Linux-style Home folder under <code className="font-mono">/data/users/&lt;folder&gt;</code>.
                </p>
                <button
                  onClick={() => setShowNewUser((s) => !s)}
                  className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  <UserPlus className="w-3.5 h-3.5" />
                  New Local User
                </button>
              </div>

              {showNewUser && (
                <form
                  onSubmit={handleCreateUser}
                  className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/50 p-4 grid grid-cols-1 sm:grid-cols-2 gap-3"
                >
                  <input
                    required
                    placeholder="Username (e.g. alice)"
                    value={newUser.username}
                    onChange={(e) => setNewUser({ ...newUser, username: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <input
                    placeholder="Display Name"
                    value={newUser.displayName}
                    onChange={(e) => setNewUser({ ...newUser, displayName: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <input
                    type="email"
                    placeholder="Email (optional)"
                    value={newUser.email}
                    onChange={(e) => setNewUser({ ...newUser, email: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <input
                    type="password"
                    required
                    minLength={8}
                    placeholder="Password (min 8 chars)"
                    value={newUser.password}
                    onChange={(e) => setNewUser({ ...newUser, password: e.target.value })}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                  />
                  <div className="sm:col-span-2 flex items-center justify-between gap-2 flex-wrap">
                    <div className="flex items-center gap-2">
                      <select
                        value={newUser.role}
                        onChange={(e) =>
                          setNewUser({ ...newUser, role: e.target.value as 'user' | 'admin' })
                        }
                        className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                      >
                        <option value="user">Role: User</option>
                        <option value="admin">Role: Admin</option>
                      </select>
                      <input
                        type="number"
                        min={0}
                        step="0.5"
                        placeholder="Quota GB (blank=default, 0=unlimited)"
                        value={newUser.quotaGb}
                        onChange={(e) => setNewUser({ ...newUser, quotaGb: e.target.value })}
                        className="h-9 w-56 px-2.5 text-xs rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                      />
                    </div>
                    <div className="flex gap-2">
                      <button
                        type="button"
                        onClick={() => setShowNewUser(false)}
                        className="h-9 px-3 rounded-lg text-xs hover:bg-zinc-200 dark:hover:bg-zinc-800"
                      >
                        Cancel
                      </button>
                      <button
                        type="submit"
                        disabled={creatingUser}
                        className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5"
                      >
                        {creatingUser && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                        Create User
                      </button>
                    </div>
                  </div>
                </form>
              )}

              <div className="overflow-x-auto rounded-xl border border-zinc-200 dark:border-zinc-800">
                <table className="w-full text-xs">
                  <thead className="bg-zinc-50 dark:bg-zinc-950/50 border-b border-zinc-200 dark:border-zinc-800 text-zinc-500">
                    <tr className="text-left">
                      <th className="py-2.5 px-3">User</th>
                      <th className="py-2.5 px-3">Source</th>
                      <th className="py-2.5 px-3">Home Folder</th>
                      <th className="py-2.5 px-3">Storage / Quota</th>
                      <th className="py-2.5 px-3">Role</th>
                      <th className="py-2.5 px-3">Status</th>
                      <th className="py-2.5 px-3 text-right">Actions</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                    {users.map((u) => {
                      const isSelf = u.id === currentUserId;
                      return (
                        <tr key={u.id}>
                          <td className="py-2.5 px-3">
                            <div className="font-medium text-zinc-900 dark:text-zinc-100">
                              {u.displayName}{' '}
                              {isSelf && <span className="text-[10px] text-blue-500">(you)</span>}
                            </div>
                            <div className="text-[11px] text-zinc-500">
                              {u.username}
                              {u.email ? ` · ${u.email}` : ''}
                            </div>
                          </td>
                          <td className="py-2.5 px-3 uppercase font-medium text-zinc-500">
                            {u.authProvider}
                          </td>
                          <td className="py-2.5 px-3 font-mono text-zinc-600 dark:text-zinc-400">
                            /users/{u.rootFolder}
                          </td>
                          <td className="py-2.5 px-3 whitespace-nowrap">
                            {(() => {
                              const used = u.usedBytes ?? 0;
                              const eff = u.effectiveQuotaBytes && u.effectiveQuotaBytes > 0 ? u.effectiveQuotaBytes : null;
                              const pct = eff ? Math.min(100, Math.max(0, (used / eff) * 100)) : 0;
                              const barColor = pct >= 95 ? 'bg-red-500' : pct >= 80 ? 'bg-amber-500' : 'bg-blue-500';
                              if (editingQuotaUserId === u.id) {
                                return (
                                  <div className="p-2 rounded-lg border border-blue-300 dark:border-blue-800 bg-blue-50/40 dark:bg-blue-950/20 space-y-1.5 min-w-[200px]">
                                    <select
                                      aria-label={`Quota mode for ${u.username}`}
                                      value={quotaMode}
                                      onChange={(e) => setQuotaMode(e.target.value as 'default' | 'unlimited' | 'custom')}
                                      className="w-full h-7 px-1.5 text-[11px] rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                                    >
                                      <option value="default">Use System Default</option>
                                      <option value="unlimited">Unlimited</option>
                                      <option value="custom">Custom Limit</option>
                                    </select>
                                    {quotaMode === 'custom' && (
                                      <div className="flex items-center gap-1">
                                        <input
                                          type="number"
                                          min="1"
                                          step="any"
                                          aria-label={`Quota value for ${u.username}`}
                                          value={quotaValue}
                                          onChange={(e) => setQuotaValue(e.target.value)}
                                          className="w-20 h-7 px-1.5 text-[11px] rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 tabular-nums"
                                        />
                                        <select
                                          aria-label={`Quota unit for ${u.username}`}
                                          value={quotaUnit}
                                          onChange={(e) => setQuotaUnit(e.target.value as 'MB' | 'GB')}
                                          className="h-7 px-1.5 text-[11px] rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                                        >
                                          <option value="MB">MB</option>
                                          <option value="GB">GB</option>
                                        </select>
                                      </div>
                                    )}
                                    <div className="flex items-center gap-1">
                                      <button
                                        type="button"
                                        onClick={async () => {
                                          if (quotaMode === 'default') {
                                            await handleUpdateUser(u.id, { clearQuota: true });
                                          } else if (quotaMode === 'unlimited') {
                                            await handleUpdateUser(u.id, { quotaBytes: 0 });
                                          } else {
                                            const n = Number(quotaValue.trim());
                                            if (!Number.isFinite(n) || n <= 0) {
                                              onNotify('error', 'Enter a positive quota size');
                                              return;
                                            }
                                            const mult = quotaUnit === 'GB' ? 1024 * 1024 * 1024 : 1024 * 1024;
                                            await handleUpdateUser(u.id, { quotaBytes: Math.round(n * mult) });
                                          }
                                          setEditingQuotaUserId(null);
                                        }}
                                        className="px-2 py-0.5 rounded bg-blue-600 hover:bg-blue-700 text-white text-[11px] font-medium"
                                      >
                                        Save
                                      </button>
                                      <button
                                        type="button"
                                        onClick={() => setEditingQuotaUserId(null)}
                                        className="px-2 py-0.5 rounded border border-zinc-300 dark:border-zinc-700 text-[11px]"
                                      >
                                        Cancel
                                      </button>
                                    </div>
                                  </div>
                                );
                              }
                              return (
                                <button
                                  type="button"
                                  onClick={() => {
                                    setEditingQuotaUserId(u.id);
                                    if (u.quotaBytes == null) {
                                      setQuotaMode('default');
                                      setQuotaValue('1');
                                      setQuotaUnit('GB');
                                    } else if (u.quotaBytes === 0) {
                                      setQuotaMode('unlimited');
                                      setQuotaValue('1');
                                      setQuotaUnit('GB');
                                    } else {
                                      setQuotaMode('custom');
                                      const gb = u.quotaBytes / (1024 * 1024 * 1024);
                                      if (gb >= 1 && Number.isInteger(Math.round(gb * 10) / 10)) {
                                        setQuotaValue(String(Math.round(gb * 10) / 10));
                                        setQuotaUnit('GB');
                                      } else {
                                        setQuotaValue(String(Math.max(1, Math.round(u.quotaBytes / (1024 * 1024)))));
                                        setQuotaUnit('MB');
                                      }
                                    }
                                  }}
                                  className="text-left group min-w-[130px] rounded px-1.5 py-1 border border-transparent hover:border-zinc-200 dark:hover:border-zinc-700 hover:bg-zinc-50 dark:hover:bg-zinc-800/60 transition-colors"
                                  title="Click to edit storage quota"
                                >
                                  <div className="flex items-center justify-between gap-2 text-[11px] font-medium tabular-nums">
                                    <span>{formatBytes(used)}</span>
                                    <span className="text-zinc-400">
                                      {eff ? `/ ${formatBytes(eff)}` : 'Unlimited'}
                                    </span>
                                  </div>
                                  {eff && (
                                    <div className="h-1 w-full rounded-full bg-zinc-200 dark:bg-zinc-800 overflow-hidden mt-1">
                                      <div className={`h-full rounded-full ${barColor}`} style={{ width: `${pct}%` }} />
                                    </div>
                                  )}
                                </button>
                              );
                            })()}
                          </td>
                          <td className="py-2.5 px-3">
                            <select
                              disabled={isSelf}
                              value={u.role}
                              onChange={(e) =>
                                handleUpdateUser(u.id, { role: e.target.value as 'admin' | 'user' })
                              }
                              className="h-7 px-2 rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 disabled:opacity-60"
                            >
                              <option value="user">user</option>
                              <option value="admin">admin</option>
                            </select>
                          </td>
                          <td className="py-2.5 px-3">
                            <button
                              disabled={isSelf}
                              onClick={() => handleUpdateUser(u.id, { disabled: !u.disabled })}
                              className={`px-2 py-0.5 rounded font-medium disabled:opacity-60 ${
                                u.disabled
                                  ? 'bg-red-100 text-red-700 dark:bg-red-950/50 dark:text-red-300'
                                  : 'bg-emerald-100 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300'
                              }`}
                            >
                              {u.disabled ? 'Disabled' : 'Active'}
                            </button>
                          </td>
                          <td className="py-2.5 px-3 text-right whitespace-nowrap">
                            <div className="inline-flex items-center gap-1">
                              {u.authProvider === 'local' && (
                                resettingPwUserId === u.id ? (
                                  <div className="inline-flex flex-col items-end gap-1">
                                    <div className="inline-flex items-center gap-1">
                                      <input
                                        type="password"
                                        minLength={8}
                                        placeholder="New password (min 8)"
                                        aria-label={`New password for ${u.username}`}
                                        value={resetPwValue}
                                        onChange={(e) => setResetPwValue(e.target.value)}
                                        className="w-36 h-7 px-2 text-[11px] rounded border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900"
                                        autoFocus
                                      />
                                      <button
                                        type="button"
                                        onClick={async () => {
                                          if (resetPwValue.length < 8) {
                                            onNotify('error', 'Password must be at least 8 characters');
                                            return;
                                          }
                                          await handleUpdateUser(u.id, {
                                            newPassword: resetPwValue,
                                            revokeAppPasswords: resetRevokeAppPasswords,
                                          });
                                          setResettingPwUserId(null);
                                          setResetPwValue('');
                                          setResetRevokeAppPasswords(false);
                                        }}
                                        className="px-2 py-0.5 rounded bg-blue-600 hover:bg-blue-700 text-white text-[11px] font-medium"
                                      >
                                        Save
                                      </button>
                                      <button
                                        type="button"
                                        onClick={() => {
                                          setResettingPwUserId(null);
                                          setResetPwValue('');
                                          setResetRevokeAppPasswords(false);
                                        }}
                                        className="px-2 py-0.5 rounded border border-zinc-300 dark:border-zinc-700 text-[11px]"
                                      >
                                        Cancel
                                      </button>
                                    </div>
                                    <label className="inline-flex items-center gap-1 text-[10px] text-zinc-500 cursor-pointer">
                                      <input
                                        type="checkbox"
                                        checked={resetRevokeAppPasswords}
                                        onChange={(e) => setResetRevokeAppPasswords(e.target.checked)}
                                        className="accent-blue-600"
                                      />
                                      Revoke WebDAV app passwords
                                    </label>
                                  </div>
                                ) : (
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setResettingPwUserId(u.id);
                                      setResetPwValue('');
                                      setResetRevokeAppPasswords(false);
                                    }}
                                    className="p-1.5 rounded hover:bg-zinc-100 dark:hover:bg-zinc-800 text-zinc-500"
                                    title="Reset password"
                                    aria-label={`Reset password for ${u.username}`}
                                  >
                                    <KeyRound className="w-3.5 h-3.5" />
                                  </button>
                                )
                              )}
                              {!isSelf && (
                                <button
                                  type="button"
                                  onClick={() => {
                                    setDeletingUser(u);
                                    setDeleteFiles(false);
                                    setConfirmUsername('');
                                  }}
                                  className="p-1.5 rounded hover:bg-red-50 dark:hover:bg-red-950/30 text-red-500"
                                  title="Delete user"
                                  aria-label={`Delete user ${u.username}`}
                                >
                                  <Trash2 className="w-3.5 h-3.5" />
                                </button>
                              )}
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>

              {deletingUser && (
                <div
                  className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
                  onClick={() => {
                    if (!isDeleting) setDeletingUser(null);
                  }}
                >
                  <div
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="delete-user-modal-title"
                    onClick={(e) => e.stopPropagation()}
                    className="w-full max-w-md rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xl space-y-4"
                  >
                    <div className="flex items-start gap-3">
                      <div className="p-2 rounded-full bg-red-100 dark:bg-red-950/50 text-red-600 dark:text-red-400 shrink-0">
                        <AlertTriangle className="w-5 h-5" />
                      </div>
                      <div>
                        <h3
                          id="delete-user-modal-title"
                          className="text-sm font-semibold text-zinc-900 dark:text-zinc-100"
                        >
                          Delete user "{deletingUser.username}"?
                        </h3>
                        <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1">
                          By default, their Home folder{' '}
                          <code className="font-mono">/data/users/{deletingUser.rootFolder}</code>{' '}
                          will be archived to{' '}
                          <code className="font-mono">
                            /data/.archived-users/{deletingUser.rootFolder}-&lt;timestamp&gt;
                          </code>
                          .
                        </p>
                      </div>
                    </div>

                    <label className="flex items-start gap-2.5 p-3 rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/70 dark:bg-zinc-950/40 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={deleteFiles}
                        onChange={(e) => {
                          setDeleteFiles(e.target.checked);
                          if (!e.target.checked) setConfirmUsername('');
                        }}
                        className="mt-0.5 accent-red-600"
                      />
                      <div className="text-xs">
                        <div className="font-medium text-zinc-900 dark:text-zinc-100">
                          Permanently delete Home folder and all files on disk
                        </div>
                        <div className="text-zinc-500 dark:text-zinc-400 mt-0.5">
                          This cannot be undone. All user files in{' '}
                          <code className="font-mono">/data/users/{deletingUser.rootFolder}</code>{' '}
                          will be permanently erased.
                        </div>
                      </div>
                    </label>

                    {deleteFiles && (
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Type <code className="font-mono font-semibold text-red-600 dark:text-red-400">{deletingUser.username}</code> to confirm permanent deletion:
                        </span>
                        <input
                          type="text"
                          value={confirmUsername}
                          onChange={(e) => setConfirmUsername(e.target.value)}
                          placeholder={deletingUser.username}
                          autoFocus
                          className="mt-1.5 w-full h-9 px-3 text-sm rounded-lg border border-red-300 dark:border-red-800 bg-white dark:bg-zinc-950"
                        />
                      </label>
                    )}

                    <div className="flex items-center justify-end gap-2 pt-1">
                      <button
                        type="button"
                        disabled={isDeleting}
                        onClick={() => setDeletingUser(null)}
                        className="h-9 px-3 rounded-lg border border-zinc-300 dark:border-zinc-700 text-xs font-medium hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-60"
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        disabled={
                          isDeleting || (deleteFiles && confirmUsername !== deletingUser.username)
                        }
                        onClick={async () => {
                          setIsDeleting(true);
                          try {
                            await handleDeleteUser(deletingUser, deleteFiles);
                            setDeletingUser(null);
                          } catch {
                            // error already notified by parent
                          } finally {
                            setIsDeleting(false);
                          }
                        }}
                        className="h-9 px-4 rounded-lg bg-red-600 hover:bg-red-700 disabled:opacity-50 text-white text-xs font-medium inline-flex items-center gap-1.5"
                      >
                        {isDeleting && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                        {deleteFiles ? 'Delete User & Files' : 'Delete & Archive Home'}
                      </button>
                    </div>
                  </div>
                </div>
              )}
            </div>

  );
}
