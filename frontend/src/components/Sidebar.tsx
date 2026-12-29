import {
  Clock,
  HardDrive,
  Home,
  Link2,
  PanelLeftClose,
  PanelLeftOpen,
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
  const usedPercent = hasQuota
    ? Math.min(100, Math.max(0, (usedBytes / storage!.quotaBytes!) * 100))
    : storage && storage.totalBytes > 0
    ? Math.min(
        100,
        Math.max(2, ((storage.totalBytes - storage.freeBytes) / storage.totalBytes) * 100)
      )
    : 0;
  const barColor =
    hasQuota && usedPercent >= 95
      ? 'bg-red-500'
      : hasQuota && usedPercent >= 80
      ? 'bg-amber-500'
      : 'bg-blue-500';
  const footerLabel = hasQuota
    ? `${formatBytes(usedBytes)} of ${formatBytes(storage!.quotaBytes!)}`
    : storage && storage.totalBytes > 0
    ? `${formatBytes(storage.freeBytes)} free of ${formatBytes(storage.totalBytes)}`
    : '';
  const footerTooltip = hasQuota
    ? `Quota: ${formatBytes(usedBytes)} used of ${formatBytes(storage!.quotaBytes!)}`
    : storage && storage.totalBytes > 0
    ? `${formatBytes(storage.freeBytes)} free of ${formatBytes(storage.totalBytes)}${
        storage.usedBytes != null ? ` · Your usage: ${formatBytes(storage.usedBytes)}` : ''
      }`
    : '';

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
      <nav aria-label="Sidebar navigation" className="flex flex-col gap-0.5 flex-1">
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
      </nav>

      {/* Subtle single-line storage / quota footer */}
      {storage && (hasQuota || storage.totalBytes > 0) && (
        <div className="pt-2 mt-2 border-t border-zinc-200/80 dark:border-zinc-800/80 px-1.5">
          {isCollapsed ? (
            <div
              className="flex justify-center py-1 text-zinc-400 dark:text-zinc-500"
              title={footerTooltip}
            >
              <HardDrive className="w-4 h-4" />
            </div>
          ) : (
            <div className="px-1 py-1" title={footerTooltip}>
              <div className="h-1 w-full rounded-full bg-zinc-200 dark:bg-zinc-800 overflow-hidden mb-1.5">
                <div
                  className={`h-full rounded-full ${barColor}`}
                  style={{ width: `${usedPercent}%` }}
                />
              </div>
              <div className="text-[11px] text-zinc-500 dark:text-zinc-400 truncate tabular-nums">
                {footerLabel}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );

  return (
    <>
      {/* Desktop slim collapsible rail */}
      <aside
        className={`hidden md:block shrink-0 border-r border-zinc-200 dark:border-zinc-800 bg-zinc-50/70 dark:bg-zinc-950/70 transition-[width] duration-150 ${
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
