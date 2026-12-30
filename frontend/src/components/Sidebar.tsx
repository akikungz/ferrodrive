import {
  Clock,
  HardDrive,
  Home,
  Link2,
  PanelLeftClose,
  PanelLeftOpen,
  PieChart,
  ShieldCheck,
  Star,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import { formatBytes } from '../api';
import type { FileScope, StorageInfo } from '../types';

interface SidebarProps {
  scope: FileScope;
  collapsed: boolean;
  mobileOpen: boolean;
  isAdmin: boolean;
  storage: StorageInfo | null;
  onToggleCollapse: () => void;
  onCloseMobile: () => void;
  onNavigate: (path: string) => void;
  onOpenShares: () => void;
}

export function Sidebar({
  scope,
  collapsed,
  mobileOpen,
  isAdmin,
  storage,
  onToggleCollapse,
  onCloseMobile,
  onNavigate,
  onOpenShares,
}: SidebarProps) {
  const navItems: Array<{
    id: string;
    label: string;
    icon: typeof Home;
    active: boolean;
    onClick: () => void;
  }> = [
    {
      id: 'home',
      label: 'My Home',
      icon: Home,
      active: scope === 'home' || scope === 'search',
      onClick: () => {
        onNavigate('/');
        onCloseMobile();
      },
    },
    {
      id: 'shared',
      label: 'Shared with me',
      icon: Users,
      active: scope === 'shared_root' || scope === 'shared_item',
      onClick: () => {
        onNavigate('/@shared');
        onCloseMobile();
      },
    },
    {
      id: 'starred',
      label: 'Starred',
      icon: Star,
      active: scope === 'starred',
      onClick: () => {
        onNavigate('/@starred');
        onCloseMobile();
      },
    },
    {
      id: 'recent',
      label: 'Recent',
      icon: Clock,
      active: scope === 'recent',
      onClick: () => {
        onNavigate('/@recent');
        onCloseMobile();
      },
    },
    {
      id: 'trash',
      label: 'Trash',
      icon: Trash2,
      active: scope === 'trash',
      onClick: () => {
        onNavigate('/@trash');
        onCloseMobile();
      },
    },
    {
      id: 'storage',
      label: 'Storage',
      icon: PieChart,
      active: scope === 'storage',
      onClick: () => {
        onNavigate('/@storage');
        onCloseMobile();
      },
    },
    {
      id: 'shares',
      label: 'Share Links',
      icon: Link2,
      active: false,
      onClick: () => {
        onOpenShares();
        onCloseMobile();
      },
    },
  ];

  const hasQuota = storage?.quotaBytes != null && storage.quotaBytes > 0;
  const usedBytes = storage?.usedBytes ?? 0;
  const quotaPercent = hasQuota
    ? Math.min(100, Math.max(0, (usedBytes / storage!.quotaBytes!) * 100))
    : 0;
  const quotaBarColor =
    quotaPercent >= 95
      ? 'bg-red-500'
      : quotaPercent >= 80
      ? 'bg-amber-500'
      : 'bg-blue-500';
  const diskTotal = storage?.totalBytes ?? 0;
  const diskFree = storage?.freeBytes ?? 0;
  const diskPercent =
    diskTotal > 0 ? Math.min(100, Math.max(2, ((diskTotal - diskFree) / diskTotal) * 100)) : 0;
  const footerTooltip = [
    hasQuota
      ? `My Quota: ${formatBytes(usedBytes)} / ${formatBytes(storage!.quotaBytes!)}`
      : `My Usage: ${formatBytes(usedBytes)} (Unlimited)`,
    diskTotal > 0
      ? `Shared Storage: ${formatBytes(diskFree)} free of ${formatBytes(diskTotal)}`
      : '',
  ]
    .filter(Boolean)
    .join(' · ');

  const renderContent = (isCollapsed: boolean, isMobile = false) => (
    <div className="h-full flex flex-col py-2.5 px-2 select-none">
      {/* Collapse / Mobile close row */}
      <div
        className={`flex items-center mb-1.5 ${
          isCollapsed ? 'justify-center' : 'justify-between px-2'
        }`}
      >
        {!isCollapsed && (
          <span className="text-[11px] font-medium uppercase tracking-wider text-zinc-400 dark:text-zinc-500">
            Browse
          </span>
        )}
        {isMobile ? (
          <button
            onClick={onCloseMobile}
            className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-900 dark:hover:text-zinc-100 hover:bg-zinc-200/70 dark:hover:bg-zinc-800 transition-colors"
            aria-label="Close sidebar"
          >
            <X className="w-4 h-4" />
          </button>
        ) : (
          <button
            onClick={onToggleCollapse}
            className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-900 dark:hover:text-zinc-100 hover:bg-zinc-200/70 dark:hover:bg-zinc-800 transition-colors"
            title={isCollapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            aria-label={isCollapsed ? 'Expand sidebar' : 'Collapse sidebar'}
          >
            {isCollapsed ? (
              <PanelLeftOpen className="w-4 h-4" />
            ) : (
              <PanelLeftClose className="w-4 h-4" />
            )}
          </button>
        )}
      </div>

      {/* Navigation */}
      <nav aria-label="Sidebar navigation" className="flex flex-col gap-0.5 flex-1 min-h-0 overflow-y-auto">
        {navItems.map(({ id, label, icon: Icon, active, onClick }) => (
          <button
            key={id}
            onClick={onClick}
            title={isCollapsed ? label : undefined}
            aria-label={label}
            className={`h-9 rounded-lg flex items-center transition-colors text-[13px] font-medium ${
              isCollapsed ? 'justify-center px-0' : 'gap-2.5 px-2.5'
            } ${
              active
                ? 'bg-blue-50 dark:bg-blue-950/50 text-blue-700 dark:text-blue-300'
                : 'text-zinc-700 dark:text-zinc-300 hover:bg-zinc-200/60 dark:hover:bg-zinc-800/80'
            }`}
          >
            <Icon
              className={`w-4 h-4 shrink-0 ${
                active ? 'text-blue-600 dark:text-blue-400' : 'text-zinc-500 dark:text-zinc-400'
              }`}
            />
            {!isCollapsed && <span className="truncate">{label}</span>}
          </button>
        ))}

        {isAdmin && (
          <>
            <div className="my-1.5 mx-1 border-t border-zinc-200/80 dark:border-zinc-800/80" />
            <button
              onClick={() => {
                onNavigate('/@admin');
                onCloseMobile();
              }}
              title={isCollapsed ? 'Admin' : undefined}
              aria-label="Admin"
              className={`h-9 rounded-lg flex items-center transition-colors text-[13px] font-medium ${
                isCollapsed ? 'justify-center px-0' : 'gap-2.5 px-2.5'
              } ${
                scope === 'admin'
                  ? 'bg-blue-50 dark:bg-blue-950/50 text-blue-700 dark:text-blue-300'
                  : 'text-zinc-700 dark:text-zinc-300 hover:bg-zinc-200/60 dark:hover:bg-zinc-800/80'
              }`}
            >
              <ShieldCheck
                className={`w-4 h-4 shrink-0 ${
                  scope === 'admin'
                    ? 'text-blue-600 dark:text-blue-400'
                    : 'text-zinc-500 dark:text-zinc-400'
                }`}
              />
              {!isCollapsed && <span className="truncate">Admin</span>}
            </button>
          </>
        )}
      </nav>

      {/* Dual storage footer: ALWAYS shows personal usage/quota AND shared storage */}
      {storage && (hasQuota || diskTotal > 0 || storage.usedBytes != null) && (
        <div className="shrink-0 pt-2 mt-2 border-t border-zinc-200/80 dark:border-zinc-800/80 px-1.5">
          <button
            type="button"
            onClick={() => {
              onNavigate('/@storage');
              onCloseMobile();
            }}
            title={footerTooltip}
            className="w-full text-left rounded-lg px-1.5 py-1.5 hover:bg-zinc-200/60 dark:hover:bg-zinc-800/70 transition-colors"
          >
            {isCollapsed ? (
              <div className="flex justify-center py-0.5 text-zinc-400 dark:text-zinc-500">
                <HardDrive className="w-4 h-4" />
              </div>
            ) : (
              <div className="space-y-2">
                {/* Personal Usage / Quota */}
                <div>
                  <div className="flex items-center justify-between text-[10px] text-zinc-500 dark:text-zinc-400 mb-0.5">
                    <span className="font-medium">My usage</span>
                    {!hasQuota && (
                      <span className="text-emerald-600 dark:text-emerald-400">Unlimited</span>
                    )}
                  </div>
                  {hasQuota && (
                    <div className="h-1 w-full rounded-full bg-zinc-200 dark:bg-zinc-800 overflow-hidden mb-1">
                      <div
                        className={`h-full rounded-full ${quotaBarColor}`}
                        style={{ width: `${quotaPercent}%` }}
                      />
                    </div>
                  )}
                  <div className="text-[11px] text-zinc-700 dark:text-zinc-300 truncate tabular-nums">
                    {hasQuota
                      ? `${formatBytes(usedBytes)} / ${formatBytes(storage.quotaBytes!)}`
                      : `${formatBytes(usedBytes)} used`}
                  </div>
                </div>

                {/* Shared Storage / Host Volume */}
                {diskTotal > 0 && (
                  <div>
                    <div className="text-[10px] font-medium text-zinc-500 dark:text-zinc-400 mb-0.5">
                      Shared storage
                    </div>
                    <div className="h-1 w-full rounded-full bg-zinc-200 dark:bg-zinc-800 overflow-hidden mb-1">
                      <div
                        className="h-full rounded-full bg-slate-500 dark:bg-slate-400"
                        style={{ width: `${diskPercent}%` }}
                      />
                    </div>
                    <div className="text-[11px] text-zinc-500 dark:text-zinc-400 truncate tabular-nums">
                      {formatBytes(diskFree)} free / {formatBytes(diskTotal)}
                    </div>
                  </div>
                )}
              </div>
            )}
          </button>
        </div>
      )}
    </div>
  );

  return (
    <>
      {/* Desktop slim collapsible rail */}
      <aside
        className={`hidden md:block shrink-0 h-full overflow-hidden border-r border-zinc-200 dark:border-zinc-800 bg-zinc-50/70 dark:bg-zinc-950/70 transition-[width] duration-150 ${
          collapsed ? 'w-[56px]' : 'w-[204px]'
        }`}
      >
        {renderContent(collapsed, false)}
      </aside>

      {/* Mobile slide-over drawer */}
      {mobileOpen && (
        <div className="fixed inset-0 z-40 md:hidden flex">
          <div
            className="fixed inset-0 bg-black/40 backdrop-blur-[1px]"
            onClick={onCloseMobile}
          />
          <aside className="relative z-50 w-[220px] max-w-[80vw] h-full bg-white dark:bg-zinc-950 border-r border-zinc-200 dark:border-zinc-800 shadow-xl">
            {renderContent(false, true)}
          </aside>
        </div>
      )}
    </>
  );
}
