export const DRAG_MOVE_MIME = 'application/x-ferrodrive-paths';

export function isInternalDrag(dt: DataTransfer | null | undefined): boolean {
  if (!dt) return false;
  return Array.from(dt.types).includes(DRAG_MOVE_MIME);
}

export function readDraggedPaths(dt: DataTransfer | null | undefined): string[] {
  if (!dt) return [];
  const raw = dt.getData(DRAG_MOVE_MIME);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) {
      return parsed.filter((p): p is string => typeof p === 'string' && p.startsWith('/'));
    }
  } catch {
    // ignore malformed drag payload
  }
  return [];
}

export function parentOfPath(p: string): string {
  const idx = p.lastIndexOf('/');
  return idx <= 0 ? '/' : p.slice(0, idx);
}

/**
 * Returns true if dropping `source` into `targetDir` is invalid or a no-op
 * (dropping onto itself, into its own descendant, or into its current parent).
 */
export function isInvalidDropTarget(source: string, targetDir: string): boolean {
  if (source === targetDir) return true;
  if (targetDir.startsWith(`${source}/`)) return true;
  if (parentOfPath(source) === targetDir) return true;
  return false;
}
