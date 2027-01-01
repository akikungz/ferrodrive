import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ChevronRight,
  Copy,
  FileText,
  Folder,
  FolderOpen,
  HardDrive,
  Home,
  Loader2,
  RefreshCw,
  Search,
  Server,
  Trash2,
} from 'lucide-react';
import { api, formatBytes, formatDate } from '../api';
import type {
  DuplicatesResponse,
  StorageInfo,
  StorageMapResponse,
  StorageNode,
} from '../types';
import { computeTreemap } from '../utils/treemap';

interface StorageViewProps {
  storage: StorageInfo | null;
  onNavigate: (path: string) => void;
  onOpenTrash: () => void;
  onRefreshStorage: () => void;
  onNotify: (type: 'success' | 'error', msg: string) => void;
}

const CATEGORY_COLORS: Record<string, { bar: string; dot: string; tile: string }> = {
  images: {
    bar: 'bg-sky-500',
    dot: 'bg-sky-500',
    tile: 'bg-sky-500/85 hover:bg-sky-500 border-sky-400/50',
  },
  videos: {
    bar: 'bg-purple-500',
    dot: 'bg-purple-500',
    tile: 'bg-purple-500/85 hover:bg-purple-500 border-purple-400/50',
  },
  audio: {
    bar: 'bg-pink-500',
    dot: 'bg-pink-500',
    tile: 'bg-pink-500/85 hover:bg-pink-500 border-pink-400/50',
  },
  documents: {
    bar: 'bg-blue-600',
    dot: 'bg-blue-600',
    tile: 'bg-blue-600/85 hover:bg-blue-600 border-blue-400/50',
  },
  archives: {
    bar: 'bg-amber-500',
    dot: 'bg-amber-500',
    tile: 'bg-amber-500/85 hover:bg-amber-500 border-amber-400/50',
  },
  code: {
    bar: 'bg-emerald-500',
    dot: 'bg-emerald-500',
    tile: 'bg-emerald-500/85 hover:bg-emerald-500 border-emerald-400/50',
  },
  other: {
    bar: 'bg-zinc-400 dark:bg-zinc-500',
    dot: 'bg-zinc-400 dark:bg-zinc-500',
    tile: 'bg-zinc-500/85 hover:bg-zinc-500 border-zinc-400/50',
  },
};

const DIR_TILE_PALETTE = [
  'bg-indigo-600/85 hover:bg-indigo-600 border-indigo-400/40',
  'bg-blue-600/85 hover:bg-blue-600 border-blue-400/40',
  'bg-cyan-600/85 hover:bg-cyan-600 border-cyan-400/40',
  'bg-teal-600/85 hover:bg-teal-600 border-teal-400/40',
  'bg-emerald-600/85 hover:bg-emerald-600 border-emerald-400/40',
  'bg-violet-600/85 hover:bg-violet-600 border-violet-400/40',
];

function parentDirOf(filePath: string): string {
  const idx = filePath.lastIndexOf('/');
  if (idx <= 0) return '/';
  return filePath.slice(0, idx);
}

function buildPathCrumbs(rootPath: string): Array<{ label: string; path: string }> {
  const crumbs = [{ label: 'My Home', path: '/' }];
  if (!rootPath || rootPath === '/') return crumbs;
  const parts = rootPath.split('/').filter(Boolean);
  let acc = '';
  for (const part of parts) {
    acc += `/${part}`;
    crumbs.push({ label: part, path: acc });
  }
  return crumbs;
}

export function StorageView({
  storage,
  onNavigate,
  onOpenTrash,
  onRefreshStorage,
  onNotify,
}: StorageViewProps) {
  const [scanPath, setScanPath] = useState('/');
  const [mapData, setMapData] = useState<StorageMapResponse | null>(null);
  const [loadingMap, setLoadingMap] = useState(true);
  const [mapError, setMapError] = useState<string | null>(null);

  const [duplicates, setDuplicates] = useState<DuplicatesResponse | null>(null);
  const [loadingDup, setLoadingDup] = useState(false);
  const [trashingPath, setTrashingPath] = useState<string | null>(null);

  const [hoveredNode, setHoveredNode] = useState<StorageNode | null>(null);
  const treemapRef = useRef<HTMLDivElement | null>(null);
  const [boxSize, setBoxSize] = useState({ width: 720, height: 320 });

  const mapSeqRef = useRef(0);
  const loadStorageMap = useCallback(async (path: string) => {
    const seq = ++mapSeqRef.current;
    setLoadingMap(true);
    setMapError(null);
    try {
      const res = await api.getStorageMap(path, 3);
      if (seq !== mapSeqRef.current) return;
      setMapData(res);
      setScanPath(res.rootPath);
    } catch (err: unknown) {
      if (seq !== mapSeqRef.current) return;
      const msg = err instanceof Error ? err.message : 'Failed to analyze storage';
      setMapError(msg);
    } finally {
      if (seq === mapSeqRef.current) setLoadingMap(false);
    }
  }, []);

  useEffect(() => {
    loadStorageMap('/');
  }, [loadStorageMap]);

  useEffect(() => {
    const el = treemapRef.current;
    if (!el) return;
    const update = () => {
      const w = Math.max(240, Math.floor(el.clientWidth));
      const h = w < 500 ? 240 : 320;
      setBoxSize({ width: w, height: h });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [mapData]);

  const handleScanDuplicates = async () => {
    setLoadingDup(true);
    try {
      const res = await api.getDuplicates();
      setDuplicates(res);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : 'Duplicate scan failed';
      onNotify('error', msg);
    } finally {
      setLoadingDup(false);
    }
  };

  const handleMoveToTrash = async (filePath: string) => {
    setTrashingPath(filePath);
    try {
      await api.deleteFiles([filePath], false);
      onNotify('success', `Moved "${filePath}" to Trash`);
      onRefreshStorage();
      await loadStorageMap(scanPath);
      if (duplicates) {
        await handleScanDuplicates();
      }
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : 'Failed to move item to Trash';
      onNotify('error', msg);
    } finally {
      setTrashingPath(null);
    }
  };

  const quota = mapData?.quota ?? storage;
  const usedBytes = quota?.usedBytes ?? 0;
  const homeBytes = quota?.homeBytes ?? usedBytes;
  const trashBytes = quota?.trashBytes ?? 0;
  const hasQuota = quota?.quotaBytes != null && quota.quotaBytes > 0;
  const quotaPct = hasQuota
    ? Math.min(100, Math.max(0, (usedBytes / quota!.quotaBytes!) * 100))
    : 0;
  const quotaBarColor =
    quotaPct >= 95 ? 'bg-red-500' : quotaPct >= 80 ? 'bg-amber-500' : 'bg-blue-600';

  const diskTotal = quota?.totalBytes ?? 0;
  const diskFree = quota?.freeBytes ?? 0;
  const diskUsed = Math.max(0, diskTotal - diskFree);
  const diskPct = diskTotal > 0 ? Math.min(100, Math.max(0, (diskUsed / diskTotal) * 100)) : 0;

  const treemapRects = useMemo(() => {
    const children = mapData?.tree.children ?? [];
    if (children.length === 0) return [];
    const items = children
      .filter((c) => c.size > 0)
      .map((c) => ({
        id: c.path,
        label: c.name,
        value: c.size,
        data: c,
      }));
    return computeTreemap(items, boxSize.width, boxSize.height);
  }, [mapData, boxSize.width, boxSize.height]);

  const crumbs = useMemo(() => buildPathCrumbs(scanPath), [scanPath]);

  const totalCatBytes = useMemo(() => {
    return (mapData?.categories ?? []).reduce((acc, c) => acc + c.bytes, 0);
  }, [mapData]);

  return (
    <div className="flex-1 shrink-0 bg-zinc-50/40 dark:bg-zinc-950/30">
      <div className="max-w-6xl mx-auto p-4 sm:p-6 pb-20 space-y-5">
        {/* Header */}
        <div className="flex items-center justify-between gap-3 flex-wrap">
          <div>
            <h1 className="text-lg font-semibold text-zinc-900 dark:text-zinc-100 flex items-center gap-2">
              <HardDrive className="w-5 h-5 text-blue-600 dark:text-blue-400" />
              Storage Analyzer
            </h1>
            <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-0.5">
              Inspect personal quota, shared disk capacity, folder sizes, and duplicate files.
            </p>
          </div>
          <button
            onClick={() => {
              onRefreshStorage();
              loadStorageMap(scanPath);
            }}
            disabled={loadingMap}
            className="h-9 px-3 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 hover:bg-zinc-100 dark:hover:bg-zinc-800 text-xs font-medium inline-flex items-center gap-1.5 disabled:opacity-60"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loadingMap ? 'animate-spin' : ''}`} />
            Refresh
          </button>
        </div>

        {/* Dual Summary Cards: My Quota & Usage + Shared Storage */}
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          <div className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
                My Quota &amp; Usage
              </span>
              {hasQuota ? (
                <span
                  className={`text-[11px] font-semibold px-2 py-0.5 rounded-full ${
                    quotaPct >= 95
                      ? 'bg-red-100 text-red-700 dark:bg-red-950/60 dark:text-red-300'
                      : quotaPct >= 80
                      ? 'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300'
                      : 'bg-blue-50 text-blue-700 dark:bg-blue-950/60 dark:text-blue-300'
                  }`}
                >
                  {quotaPct.toFixed(1)}% used
                </span>
              ) : (
                <span className="text-[11px] font-medium px-2 py-0.5 rounded-full bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                  Unlimited
                </span>
              )}
            </div>

            <div className="flex items-baseline gap-2 tabular-nums">
              <span className="text-2xl font-bold text-zinc-900 dark:text-zinc-100">
                {formatBytes(usedBytes)}
              </span>
              {hasQuota && (
                <span className="text-sm text-zinc-500 dark:text-zinc-400">
                  of {formatBytes(quota!.quotaBytes!)}
                </span>
              )}
            </div>

            {hasQuota && (
              <div className="h-2 w-full rounded-full bg-zinc-100 dark:bg-zinc-800 overflow-hidden">
                <div
                  className={`h-full rounded-full transition-all ${quotaBarColor}`}
                  style={{ width: `${quotaPct}%` }}
                />
              </div>
            )}

            <div className="flex items-center justify-between text-xs text-zinc-500 dark:text-zinc-400 pt-0.5">
              <span>
                Home: <strong className="text-zinc-700 dark:text-zinc-200">{formatBytes(homeBytes)}</strong>
                {' · '}
                Trash: <strong className="text-zinc-700 dark:text-zinc-200">{formatBytes(trashBytes)}</strong>
              </span>
              {trashBytes > 0 && (
                <button
                  onClick={onOpenTrash}
                  className="text-blue-600 dark:text-blue-400 hover:underline font-medium"
                >
                  Empty Trash
                </button>
              )}
            </div>
          </div>

          <div className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400 flex items-center gap-1.5">
                <Server className="w-3.5 h-3.5" />
                Shared Storage (Disk)
              </span>
              <span className="text-[11px] font-medium text-zinc-500 dark:text-zinc-400 tabular-nums">
                {diskPct.toFixed(1)}% used
              </span>
            </div>

            <div className="flex items-baseline gap-2 tabular-nums">
              <span className="text-2xl font-bold text-zinc-900 dark:text-zinc-100">
                {formatBytes(diskFree)}
              </span>
              <span className="text-sm text-zinc-500 dark:text-zinc-400">
                free of {formatBytes(diskTotal)}
              </span>
            </div>

            <div className="h-2 w-full rounded-full bg-zinc-100 dark:bg-zinc-800 overflow-hidden">
              <div
                className="h-full rounded-full bg-slate-500 dark:bg-slate-400 transition-all"
                style={{ width: `${diskPct}%` }}
              />
            </div>

            <div className="text-xs text-zinc-500 dark:text-zinc-400 pt-0.5 tabular-nums">
              {formatBytes(diskUsed)} allocated on host volume
            </div>
          </div>
        </div>

        {mapError && (
          <div className="rounded-xl border border-red-200 dark:border-red-900 bg-red-50 dark:bg-red-950/30 p-3 text-xs text-red-700 dark:text-red-300 flex items-center gap-2">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            {mapError}
          </div>
        )}

        {/* Category Breakdown */}
        {mapData && (
          <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 space-y-3">
            <div className="flex items-center justify-between flex-wrap gap-2">
              <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                Breakdown by Type
              </h2>
              <span className="text-xs text-zinc-500 dark:text-zinc-400 tabular-nums">
                {mapData.fileCount} files · {mapData.dirCount} folders · {formatBytes(mapData.totalBytes)}
              </span>
            </div>

            <div className="h-3 w-full rounded-full bg-zinc-100 dark:bg-zinc-800 overflow-hidden flex">
              {totalCatBytes > 0 &&
                mapData.categories
                  .filter((c) => c.bytes > 0)
                  .map((c) => {
                    const pct = (c.bytes / totalCatBytes) * 100;
                    const color = CATEGORY_COLORS[c.id]?.bar ?? CATEGORY_COLORS.other.bar;
                    return (
                      <div
                        key={c.id}
                        className={`${color} h-full transition-all`}
                        style={{ width: `${Math.max(0.5, pct)}%` }}
                        title={`${c.label}: ${formatBytes(c.bytes)} (${pct.toFixed(1)}%)`}
                      />
                    );
                  })}
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-7 gap-2 text-xs">
              {mapData.categories.map((c) => {
                const dot = CATEGORY_COLORS[c.id]?.dot ?? CATEGORY_COLORS.other.dot;
                return (
                  <div
                    key={c.id}
                    className="flex items-center gap-2 rounded-lg bg-zinc-50 dark:bg-zinc-950/60 px-2.5 py-1.5"
                  >
                    <span className={`w-2.5 h-2.5 rounded-full shrink-0 ${dot}`} />
                    <div className="min-w-0">
                      <div className="font-medium text-zinc-800 dark:text-zinc-200 truncate">
                        {c.label}
                      </div>
                      <div className="text-[11px] text-zinc-500 dark:text-zinc-400 tabular-nums">
                        {formatBytes(c.bytes)}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        )}

        {/* Interactive Squarified Treemap */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 space-y-3">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-1 text-sm min-w-0 overflow-x-auto">
              {crumbs.map((crumb, idx) => (
                <div key={crumb.path} className="flex items-center shrink-0">
                  {idx > 0 && <ChevronRight className="w-4 h-4 text-zinc-400 mx-0.5" />}
                  <button
                    onClick={() => loadStorageMap(crumb.path)}
                    className={`inline-flex items-center gap-1 px-2 py-1 rounded-md text-xs font-medium transition-colors ${
                      idx === crumbs.length - 1
                        ? 'bg-zinc-200/70 dark:bg-zinc-800 text-zinc-900 dark:text-zinc-100'
                        : 'text-zinc-600 dark:text-zinc-400 hover:bg-zinc-100 dark:hover:bg-zinc-800'
                    }`}
                  >
                    {idx === 0 && <Home className="w-3.5 h-3.5" />}
                    {crumb.label}
                  </button>
                </div>
              ))}
            </div>
            {mapData?.truncated && (
              <span className="text-[11px] text-amber-600 dark:text-amber-400 flex items-center gap-1">
                <AlertTriangle className="w-3.5 h-3.5" />
                Scan capped at 20,000 entries
              </span>
            )}
          </div>

          <div
            ref={treemapRef}
            className="relative w-full rounded-lg overflow-hidden bg-zinc-100 dark:bg-zinc-950 border border-zinc-200 dark:border-zinc-800"
            style={{ height: `${boxSize.height}px` }}
            onMouseLeave={() => setHoveredNode(null)}
          >
            {loadingMap && !mapData ? (
              <div className="h-full flex items-center justify-center text-sm text-zinc-500 gap-2">
                <Loader2 className="w-4 h-4 animate-spin" />
                Analyzing storage...
              </div>
            ) : treemapRects.length === 0 ? (
              <div className="h-full flex items-center justify-center text-sm text-zinc-500">
                No files in this folder yet.
              </div>
            ) : (
              treemapRects.map((rect, idx) => {
                const node = rect.data!;
                const isDir = node.kind === 'dir';
                const tileClass = isDir
                  ? DIR_TILE_PALETTE[idx % DIR_TILE_PALETTE.length]
                  : CATEGORY_COLORS.other.tile;
                const pct =
                  mapData && mapData.totalBytes > 0
                    ? (node.size / mapData.totalBytes) * 100
                    : 0;
                const showLabel = rect.width >= 64 && rect.height >= 36;
                const showSize = rect.width >= 76 && rect.height >= 52;
                return (
                  <button
                    key={rect.id}
                    type="button"
                    onMouseEnter={() => setHoveredNode(node)}
                    onClick={() => {
                      if (isDir) {
                        loadStorageMap(node.path);
                      } else {
                        onNavigate(parentDirOf(node.path));
                      }
                    }}
                    title={`${node.name} (${formatBytes(node.size)} · ${pct.toFixed(1)}%)`}
                    className={`absolute border text-white text-left p-2 overflow-hidden transition-colors cursor-pointer ${tileClass}`}
                    style={{
                      left: `${rect.x}px`,
                      top: `${rect.y}px`,
                      width: `${rect.width}px`,
                      height: `${rect.height}px`,
                    }}
                  >
                    {showLabel && (
                      <div className="flex items-center gap-1 min-w-0">
                        {isDir ? (
                          <Folder className="w-3.5 h-3.5 shrink-0 opacity-90" />
                        ) : (
                          <FileText className="w-3.5 h-3.5 shrink-0 opacity-90" />
                        )}
                        <span className="text-xs font-medium truncate">{node.name}</span>
                      </div>
                    )}
                    {showSize && (
                      <div className="text-[11px] opacity-85 tabular-nums mt-0.5 truncate">
                        {formatBytes(node.size)} · {pct.toFixed(1)}%
                      </div>
                    )}
                  </button>
                );
              })
            )}
          </div>

          <div className="min-h-5 text-xs text-zinc-500 dark:text-zinc-400 flex items-center justify-between gap-2">
            {hoveredNode ? (
              <span className="truncate">
                <strong className="text-zinc-800 dark:text-zinc-200">{hoveredNode.path}</strong>
                {' · '}
                {formatBytes(hoveredNode.size)}
                {hoveredNode.kind === 'dir' ? ` · ${hoveredNode.fileCount} files (click to drill down)` : ' (click to open folder)'}
              </span>
            ) : (
              <span>Click a folder tile to drill down, or a file tile to jump to its folder.</span>
            )}
          </div>
        </section>

        {/* Top 20 Largest Files */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 overflow-hidden">
          <div className="px-4 py-3 border-b border-zinc-200 dark:border-zinc-800">
            <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              Largest Files
            </h2>
          </div>
          {!mapData || mapData.largestFiles.length === 0 ? (
            <div className="p-6 text-center text-xs text-zinc-500">No files found.</div>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-xs">
                <thead className="bg-zinc-50 dark:bg-zinc-950/60 text-zinc-500 dark:text-zinc-400 border-b border-zinc-200 dark:border-zinc-800">
                  <tr className="text-left">
                    <th className="py-2 px-4 font-medium">File</th>
                    <th className="py-2 px-3 font-medium">Size</th>
                    <th className="py-2 px-3 font-medium hidden sm:table-cell">Modified</th>
                    <th className="py-2 px-4 font-medium text-right">Actions</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                  {mapData.largestFiles.map((file) => (
                    <tr key={file.path} className="hover:bg-zinc-50 dark:hover:bg-zinc-800/40">
                      <td className="py-2 px-4 max-w-0 w-full">
                        <div className="font-medium text-zinc-900 dark:text-zinc-100 truncate">
                          {file.name}
                        </div>
                        <div className="text-[11px] text-zinc-500 font-mono truncate">
                          {file.path}
                        </div>
                      </td>
                      <td className="py-2 px-3 whitespace-nowrap font-medium tabular-nums">
                        {formatBytes(file.size)}
                      </td>
                      <td className="py-2 px-3 whitespace-nowrap text-zinc-500 hidden sm:table-cell">
                        {formatDate(file.modifiedAt)}
                      </td>
                      <td className="py-2 px-4 whitespace-nowrap text-right">
                        <div className="inline-flex items-center gap-1">
                          <button
                            onClick={() => onNavigate(parentDirOf(file.path))}
                            className="p-1.5 rounded hover:bg-zinc-200/70 dark:hover:bg-zinc-700 text-zinc-600 dark:text-zinc-300"
                            title="Open containing folder"
                          >
                            <FolderOpen className="w-3.5 h-3.5" />
                          </button>
                          <button
                            disabled={trashingPath === file.path}
                            onClick={() => handleMoveToTrash(file.path)}
                            className="p-1.5 rounded hover:bg-red-50 dark:hover:bg-red-950/40 text-red-500 disabled:opacity-50"
                            title="Move to Trash"
                          >
                            {trashingPath === file.path ? (
                              <Loader2 className="w-3.5 h-3.5 animate-spin" />
                            ) : (
                              <Trash2 className="w-3.5 h-3.5" />
                            )}
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>

        {/* Duplicate File Finder */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 space-y-3">
          <div className="flex items-center justify-between gap-3 flex-wrap">
            <div>
              <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100 flex items-center gap-1.5">
                <Copy className="w-4 h-4 text-amber-500" />
                Duplicate File Finder
              </h2>
              <p className="text-xs text-zinc-500 dark:text-zinc-400">
                Matches exact file size first, then verifies with SHA-256 content hashing.
              </p>
            </div>
            <button
              onClick={handleScanDuplicates}
              disabled={loadingDup}
              className="h-9 px-3.5 rounded-lg bg-blue-600 hover:bg-blue-700 disabled:opacity-60 text-white text-xs font-medium inline-flex items-center gap-1.5"
            >
              {loadingDup ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Search className="w-3.5 h-3.5" />
              )}
              {duplicates ? 'Rescan Duplicates' : 'Scan for Duplicates'}
            </button>
          </div>

          {duplicates && (
            <div className="space-y-3">
              <div className="rounded-lg bg-zinc-50 dark:bg-zinc-950/60 border border-zinc-200 dark:border-zinc-800 px-3 py-2 text-xs flex items-center justify-between flex-wrap gap-2">
                <span>
                  Scanned <strong>{duplicates.scannedFiles}</strong> files · Found{' '}
                  <strong>{duplicates.groups.length}</strong> duplicate groups
                </span>
                <span className="font-semibold text-amber-700 dark:text-amber-300 tabular-nums">
                  Reclaimable: {formatBytes(duplicates.totalWastedBytes)}
                </span>
              </div>

              {duplicates.groups.length === 0 ? (
                <div className="text-center py-4 text-xs text-zinc-500">
                  No duplicate files found. Your storage is clean!
                </div>
              ) : (
                <div className="space-y-2.5">
                  {duplicates.groups.map((group) => (
                    <div
                      key={group.hash}
                      className="rounded-lg border border-zinc-200 dark:border-zinc-800 overflow-hidden"
                    >
                      <div className="px-3 py-2 bg-zinc-50 dark:bg-zinc-950/60 border-b border-zinc-200 dark:border-zinc-800 flex items-center justify-between text-xs gap-2 flex-wrap">
                        <span className="font-mono text-[11px] text-zinc-500">
                          SHA-256: {group.hash.slice(0, 16)}…
                        </span>
                        <span className="tabular-nums text-zinc-600 dark:text-zinc-300">
                          {formatBytes(group.size)} each ·{' '}
                          <strong className="text-amber-600 dark:text-amber-400">
                            {formatBytes(group.wastedBytes)} wasted
                          </strong>
                        </span>
                      </div>
                      <ul className="divide-y divide-zinc-100 dark:divide-zinc-800">
                        {group.files.map((f, fIdx) => (
                          <li
                            key={f.path}
                            className="px-3 py-2 flex items-center justify-between gap-2 text-xs"
                          >
                            <div className="min-w-0">
                              <div className="flex items-center gap-1.5 min-w-0">
                                <span className="font-mono truncate text-zinc-800 dark:text-zinc-200">
                                  {f.path}
                                </span>
                                {fIdx === 0 && (
                                  <span className="px-1.5 py-0.5 rounded bg-emerald-100 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300 text-[10px] font-medium shrink-0">
                                    Keep
                                  </span>
                                )}
                              </div>
                            </div>
                            <button
                              disabled={trashingPath === f.path}
                              onClick={() => handleMoveToTrash(f.path)}
                              className="px-2 py-1 rounded text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 inline-flex items-center gap-1 shrink-0 disabled:opacity-50"
                            >
                              {trashingPath === f.path ? (
                                <Loader2 className="w-3 h-3 animate-spin" />
                              ) : (
                                <Trash2 className="w-3 h-3" />
                              )}
                              Trash
                            </button>
                          </li>
                        ))}
                      </ul>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
