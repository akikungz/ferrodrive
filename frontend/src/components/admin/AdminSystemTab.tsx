import { CheckCircle2, Loader2 } from 'lucide-react';
import type { RuntimeSettingsDto } from '../../types';

interface AdminSystemTabProps {
  settings: RuntimeSettingsDto;
  setSettings: React.Dispatch<React.SetStateAction<RuntimeSettingsDto>>;
  defaultQuotaValue: string;
  setDefaultQuotaValue: (v: string) => void;
  defaultQuotaUnit: 'MB' | 'GB';
  setDefaultQuotaUnit: (v: 'MB' | 'GB') => void;
  savingSettings: boolean;
  handleSaveSettings: (e: React.FormEvent) => Promise<void>;
}

export function AdminSystemTab({
  settings,
  setSettings,
  defaultQuotaValue,
  setDefaultQuotaValue,
  defaultQuotaUnit,
  setDefaultQuotaUnit,
  savingSettings,
  handleSaveSettings,
}: AdminSystemTabProps) {
  return (
            <form onSubmit={handleSaveSettings} className="max-w-lg space-y-4">
              <label className="block">
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Application Name
                </span>
                <input
                  type="text"
                  required
                  value={settings.appName}
                  onChange={(e) => setSettings({ ...settings, appName: e.target.value })}
                  className="mt-1 w-full h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
              </label>

              <label className="block">
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Public Base URL (optional)
                </span>
                <input
                  type="url"
                  placeholder="https://drive.example.com (leave blank to auto-detect from proxy headers)"
                  value={settings.appBaseUrl}
                  onChange={(e) => setSettings({ ...settings, appBaseUrl: e.target.value })}
                  className="mt-1 w-full h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
              </label>

              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-zinc-200 dark:border-zinc-800 cursor-pointer">
                <input
                  type="checkbox"
                  checked={settings.localAuthEnabled}
                  onChange={(e) =>
                    setSettings({ ...settings, localAuthEnabled: e.target.checked })
                  }
                  className="mt-0.5 accent-blue-600"
                />
                <div>
                  <div className="text-sm font-medium">Allow Local Password Login</div>
                  <div className="text-xs text-zinc-500">
                    Keep enabled as a fallback admin login alongside OIDC / LDAP.
                  </div>
                </div>
              </label>

              <label className="flex items-start gap-2.5 p-3 rounded-xl border border-zinc-200 dark:border-zinc-800 cursor-pointer">
                <input
                  type="checkbox"
                  checked={settings.allowPublicShares}
                  onChange={(e) =>
                    setSettings({ ...settings, allowPublicShares: e.target.checked })
                  }
                  className="mt-0.5 accent-blue-600"
                />
                <div>
                  <div className="text-sm font-medium">Allow Public Share Links (/s/...)</div>
                  <div className="text-xs text-zinc-500">
                    When disabled, users can still share items internally with other users in Ferrodrive.
                  </div>
                </div>
              </label>

              <label className="block">
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Trash Retention (days)
                </span>
                <input
                  type="number"
                  min={1}
                  max={365}
                  value={settings.trashRetentionDays ?? 30}
                  onChange={(e) =>
                    setSettings({
                      ...settings,
                      trashRetentionDays: Math.max(1, Math.min(365, Number(e.target.value) || 30)),
                    })
                  }
                  className="mt-1 w-32 h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                />
                <p className="text-[11px] text-zinc-500 mt-1">
                  Items moved to Trash are automatically deleted after this many days (1–365).
                </p>
              </label>

              <div>
                <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
                  Default User Storage Quota (optional)
                </span>
                <div className="mt-1 flex items-center gap-2">
                  <input
                    type="number"
                    min={1}
                    placeholder="Unlimited"
                    value={defaultQuotaValue}
                    onChange={(e) => setDefaultQuotaValue(e.target.value)}
                    className="w-36 h-9 px-3 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                  />
                  <select
                    value={defaultQuotaUnit}
                    onChange={(e) => setDefaultQuotaUnit(e.target.value as 'MB' | 'GB')}
                    className="h-9 px-2.5 text-sm rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                  >
                    <option value="MB">MB</option>
                    <option value="GB">GB</option>
                  </select>
                </div>
                <p className="text-[11px] text-zinc-500 mt-1">
                  Applies to all users without a custom per-user quota. Leave blank for unlimited.
                </p>
              </div>

              <button
                type="submit"
                disabled={savingSettings}
                className="h-9 px-4 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-sm font-medium flex items-center gap-1.5"
              >
                {savingSettings ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <CheckCircle2 className="w-4 h-4" />
                )}
                Save System Settings
              </button>
            </form>

  );
}
