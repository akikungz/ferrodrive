import {
  Copy,
  Loader2,
  Pencil,
  Plus,
  Trash2,
  Zap,
} from 'lucide-react';
import type { IdentityProviderDto } from '../../types';
import type { EditingIdpState } from './idpDefaults';

interface AdminIdpTabProps {
  idps: IdentityProviderDto[];
  editingIdp: EditingIdpState | null;
  setEditingIdp: React.Dispatch<React.SetStateAction<EditingIdpState | null>>;
  savingIdp: boolean;
  testingIdp: boolean;
  testResult: { ok: boolean; msg: string } | null;
  effectiveOrigin: string;
  openNewIdp: (kind: 'oidc' | 'ldap') => void;
  openEditIdp: (p: IdentityProviderDto) => void;
  handleSaveIdp: (e: React.FormEvent) => void;
  handleTestIdp: () => void;
  handleToggleIdp: (p: IdentityProviderDto) => void;
  handleDeleteIdp: (id: string) => void;
  onNotify: (type: 'success' | 'error', msg: string) => void;
}

export function AdminIdpTab({
  idps,
  editingIdp,
  setEditingIdp,
  savingIdp,
  testingIdp,
  testResult,
  effectiveOrigin,
  openNewIdp,
  openEditIdp,
  handleSaveIdp,
  handleTestIdp,
  handleToggleIdp,
  handleDeleteIdp,
  onNotify,
}: AdminIdpTabProps) {
  return editingIdp ? (
              <form onSubmit={handleSaveIdp} className="space-y-4">
                <div className="flex items-center justify-between">
                  <h3 className="font-semibold text-sm">
                    {editingIdp.isNew ? 'Add' : 'Edit'}{' '}
                    {editingIdp.kind === 'oidc' ? 'OpenID Connect (OIDC)' : 'LDAP / Active Directory'}{' '}
                    Provider
                  </h3>
                  <button
                    type="button"
                    onClick={() => setEditingIdp(null)}
                    className="text-xs text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"
                  >
                    ← Back to list
                  </button>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                  <label className="block sm:col-span-1">
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">Provider ID (slug)</span>
                    <input
                      type="text"
                      required
                      disabled={!editingIdp.isNew}
                      value={editingIdp.id}
                      onChange={(e) => setEditingIdp({ ...editingIdp, id: e.target.value })}
                      className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 disabled:opacity-60 font-mono"
                    />
                  </label>
                  <label className="block sm:col-span-1">
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">Display Name</span>
                    <input
                      type="text"
                      required
                      value={editingIdp.name}
                      onChange={(e) => setEditingIdp({ ...editingIdp, name: e.target.value })}
                      className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                    />
                  </label>
                  <label className="block sm:col-span-1">
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">Sort Priority</span>
                    <input
                      type="number"
                      value={editingIdp.priority}
                      onChange={(e) =>
                        setEditingIdp({ ...editingIdp, priority: parseInt(e.target.value || '0', 10) })
                      }
                      className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                    />
                  </label>
                </div>

                {editingIdp.kind === 'oidc' ? (
                  <div className="space-y-3 rounded-xl border border-zinc-200 dark:border-zinc-800 p-4 bg-zinc-50/50 dark:bg-zinc-950/30">
                    <div className="p-2.5 rounded-lg bg-blue-50 dark:bg-blue-950/40 border border-blue-200 dark:border-blue-900 text-xs flex items-center justify-between gap-2">
                      <div className="min-w-0">
                        <span className="font-medium text-blue-700 dark:text-blue-300">Callback URL: </span>
                        <code className="font-mono break-all text-blue-800 dark:text-blue-200">
                          {effectiveOrigin}/api/auth/oidc/{editingIdp.id || 'provider'}/callback
                        </code>
                      </div>
                      <button
                        type="button"
                        onClick={() => {
                          navigator.clipboard
                            .writeText(`${effectiveOrigin}/api/auth/oidc/${editingIdp.id}/callback`)
                            .catch(() => {});
                          onNotify('success', 'Callback URL copied');
                        }}
                        className="p-1.5 rounded hover:bg-blue-200/50 dark:hover:bg-blue-900/50 text-blue-600 shrink-0"
                        title="Copy Callback URL"
                      >
                        <Copy className="w-3.5 h-3.5" />
                      </button>
                    </div>

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Issuer URL</span>
                        <input
                          type="url"
                          required
                          placeholder="https://auth.example.com/application/o/ferrodrive/"
                          value={editingIdp.config.issuerUrl || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, issuerUrl: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Client ID</span>
                        <input
                          type="text"
                          required
                          value={editingIdp.config.clientId || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, clientId: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Client Secret {editingIdp.hasSecret ? '(leave blank to keep existing)' : ''}
                        </span>
                        <input
                          type="password"
                          value={editingIdp.secret}
                          onChange={(e) => setEditingIdp({ ...editingIdp, secret: e.target.value })}
                          placeholder={editingIdp.hasSecret ? '••••••••' : 'Optional for public PKCE'}
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Scopes</span>
                        <input
                          type="text"
                          value={editingIdp.config.scopes || 'openid profile email'}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, scopes: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Groups Claim</span>
                        <input
                          type="text"
                          value={editingIdp.config.groupsClaim || 'groups'}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, groupsClaim: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Allowed Group (optional)</span>
                        <input
                          type="text"
                          value={editingIdp.config.allowedGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, allowedGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Admin Group (optional)</span>
                        <input
                          type="text"
                          value={editingIdp.config.adminGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, adminGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                    </div>
                  </div>
                ) : (
                  <div className="space-y-3 rounded-xl border border-zinc-200 dark:border-zinc-800 p-4 bg-zinc-50/50 dark:bg-zinc-950/30">
                    <div className="flex items-center gap-2 text-xs">
                      <span className="text-zinc-500">Quick presets:</span>
                      <button
                        type="button"
                        onClick={() =>
                          setEditingIdp({
                            ...editingIdp,
                            config: {
                              ...editingIdp.config,
                              userFilter: '(&(objectClass=inetOrgPerson)(|(uid={username})(mail={username})))',
                              attrUsername: 'uid',
                              attrDisplayName: 'cn',
                              attrEmail: 'mail',
                              attrGroups: 'memberOf',
                            },
                          })
                        }
                        className="px-2 py-1 rounded bg-zinc-200 dark:bg-zinc-800 hover:bg-zinc-300 dark:hover:bg-zinc-700"
                      >
                        OpenLDAP / Authentik
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          setEditingIdp({
                            ...editingIdp,
                            config: {
                              ...editingIdp.config,
                              userFilter: '(&(objectClass=user)(|(sAMAccountName={username})(mail={username})))',
                              attrUsername: 'sAMAccountName',
                              attrDisplayName: 'displayName',
                              attrEmail: 'mail',
                              attrGroups: 'memberOf',
                            },
                          })
                        }
                        className="px-2 py-1 rounded bg-zinc-200 dark:bg-zinc-800 hover:bg-zinc-300 dark:hover:bg-zinc-700"
                      >
                        Active Directory
                      </button>
                    </div>

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Server URL (ldaps:// or ldap://)
                        </span>
                        <input
                          type="text"
                          required
                          value={editingIdp.config.url || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, url: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <div className="sm:col-span-2 flex items-center gap-5 text-xs">
                        <label className="flex items-center gap-2 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={!!editingIdp.config.startTls}
                            onChange={(e) =>
                              setEditingIdp({
                                ...editingIdp,
                                config: { ...editingIdp.config, startTls: e.target.checked },
                              })
                            }
                            className="accent-blue-600"
                          />
                          Use StartTLS (for ldap:// port 389)
                        </label>
                        <label className="flex items-center gap-2 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={!!editingIdp.config.skipTlsVerify}
                            onChange={(e) =>
                              setEditingIdp({
                                ...editingIdp,
                                config: { ...editingIdp.config, skipTlsVerify: e.target.checked },
                              })
                            }
                            className="accent-blue-600"
                          />
                          Skip TLS cert verify (self-signed lab cert)
                        </label>
                      </div>

                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Service Bind DN (recommended)
                        </span>
                        <input
                          type="text"
                          placeholder="cn=readonly,dc=example,dc=com"
                          value={editingIdp.config.bindDn || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, bindDn: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Bind Password {editingIdp.hasSecret ? '(leave blank to keep)' : ''}
                        </span>
                        <input
                          type="password"
                          value={editingIdp.secret}
                          onChange={(e) => setEditingIdp({ ...editingIdp, secret: e.target.value })}
                          placeholder={editingIdp.hasSecret ? '••••••••' : ''}
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>

                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">User Base DN</span>
                        <input
                          type="text"
                          placeholder="ou=users,dc=example,dc=com"
                          value={editingIdp.config.userBaseDn || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, userBaseDn: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">User Search Filter</span>
                        <input
                          type="text"
                          value={editingIdp.config.userFilter || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, userFilter: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <label className="block sm:col-span-2">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">
                          Direct Bind DN Template (optional alternative to Service Bind + Search)
                        </span>
                        <input
                          type="text"
                          placeholder="uid={username},ou=users,dc=example,dc=com"
                          value={editingIdp.config.directBindTemplate || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, directBindTemplate: e.target.value },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 font-mono"
                        />
                      </label>

                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Allowed Group (DN or CN)</span>
                        <input
                          type="text"
                          value={editingIdp.config.allowedGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, allowedGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                      <label className="block">
                        <span className="text-xs text-zinc-600 dark:text-zinc-400">Admin Group (DN or CN)</span>
                        <input
                          type="text"
                          value={editingIdp.config.adminGroup || ''}
                          onChange={(e) =>
                            setEditingIdp({
                              ...editingIdp,
                              config: { ...editingIdp.config, adminGroup: e.target.value || null },
                            })
                          }
                          className="mt-1 w-full h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                        />
                      </label>
                    </div>
                  </div>
                )}

                {testResult && (
                  <div
                    className={`p-3 rounded-lg text-xs border ${
                      testResult.ok
                        ? 'bg-emerald-50 dark:bg-emerald-950/30 border-emerald-200 dark:border-emerald-900 text-emerald-700 dark:text-emerald-300'
                        : 'bg-red-50 dark:bg-red-950/30 border-red-200 dark:border-red-900 text-red-700 dark:text-red-300'
                    }`}
                  >
                    {testResult.msg}
                  </div>
                )}

                <div className="flex items-center justify-between pt-2">
                  <label className="flex items-center gap-2 text-xs font-medium cursor-pointer">
                    <input
                      type="checkbox"
                      checked={editingIdp.enabled}
                      onChange={(e) => setEditingIdp({ ...editingIdp, enabled: e.target.checked })}
                      className="accent-blue-600"
                    />
                    Enabled
                  </label>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={handleTestIdp}
                      disabled={testingIdp}
                      className="h-9 px-3 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5"
                    >
                      {testingIdp ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Zap className="w-3.5 h-3.5 text-amber-500" />
                      )}
                      Test Connection
                    </button>
                    <button
                      type="submit"
                      disabled={savingIdp}
                      className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-xs font-medium flex items-center gap-1.5"
                    >
                      {savingIdp && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                      Save Provider
                    </button>
                  </div>
                </div>
              </form>
            ) : (
              <div className="space-y-4">
                <div className="flex items-center justify-between flex-wrap gap-2">
                  <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Connect multiple OpenID Connect (Authentik, Keycloak, Pocket ID) or LDAP / AD directories simultaneously.
                  </p>
                  <div className="flex items-center gap-2">
                    <button
                      onClick={() => openNewIdp('oidc')}
                      className="h-8 px-3 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium flex items-center gap-1.5"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      Add OIDC
                    </button>
                    <button
                      onClick={() => openNewIdp('ldap')}
                      className="h-8 px-3 rounded-lg border border-zinc-300 dark:border-zinc-700 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium flex items-center gap-1.5"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      Add LDAP
                    </button>
                  </div>
                </div>

                {idps.length === 0 ? (
                  <div className="text-center py-12 border border-dashed border-zinc-200 dark:border-zinc-800 rounded-xl text-sm text-zinc-500">
                    No external identity providers configured yet. Local account login is active.
                  </div>
                ) : (
                  <div className="space-y-2">
                    {idps.map((p) => (
                      <div
                        key={p.id}
                        className="rounded-xl border border-zinc-200 dark:border-zinc-800 p-3.5 flex items-center justify-between gap-3"
                      >
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <span className="font-semibold text-sm truncate">{p.name}</span>
                            <span
                              className={`text-[10px] font-semibold uppercase px-1.5 py-0.5 rounded ${
                                p.kind === 'oidc'
                                  ? 'bg-blue-100 text-blue-700 dark:bg-blue-950 dark:text-blue-300'
                                  : 'bg-purple-100 text-purple-700 dark:bg-purple-950 dark:text-purple-300'
                              }`}
                            >
                              {p.kind}
                            </span>
                            {!p.enabled && (
                              <span className="text-[10px] px-1.5 py-0.5 rounded bg-zinc-200 dark:bg-zinc-800 text-zinc-500">
                                Disabled
                              </span>
                            )}
                          </div>
                          <div className="text-[11px] text-zinc-500 dark:text-zinc-400 font-mono truncate mt-0.5">
                            id: {p.id} ·{' '}
                            {p.kind === 'oidc'
                              ? (p.config as any).issuerUrl
                              : (p.config as any).url}
                          </div>
                        </div>

                        <div className="flex items-center gap-1.5 shrink-0">
                          <button
                            onClick={() => handleToggleIdp(p)}
                            className={`h-7 px-2.5 rounded-md text-[11px] font-medium border transition-colors ${
                              p.enabled
                                ? 'border-emerald-300 text-emerald-700 dark:border-emerald-800 dark:text-emerald-300'
                                : 'border-zinc-300 text-zinc-500 dark:border-zinc-700'
                            }`}
                          >
                            {p.enabled ? 'Enabled' : 'Disabled'}
                          </button>
                          <button
                            onClick={() => openEditIdp(p)}
                            className="p-1.5 rounded-lg hover:bg-zinc-100 dark:hover:bg-zinc-800 text-zinc-600 dark:text-zinc-300"
                            title="Edit"
                          >
                            <Pencil className="w-4 h-4" />
                          </button>
                          <button
                            onClick={() => handleDeleteIdp(p.id)}
                            className="p-1.5 rounded-lg hover:bg-red-50 dark:hover:bg-red-950/30 text-red-500"
                            title="Delete"
                          >
                            <Trash2 className="w-4 h-4" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            );
}
