import type { ThemeMode, ViewMode } from '../types';

export function sanitizeTheme(raw: unknown): ThemeMode {
  if (raw === 'dark') return 'dark';
  if (raw === 'light') return 'light';
  return 'system';
}

export function sanitizeViewMode(raw: unknown): ViewMode {
  return raw === 'grid' ? 'grid' : 'list';
}

export function applyTheme(mode: ThemeMode) {
  const root = document.documentElement;
  if (mode === 'dark') {
    root.classList.add('dark');
  } else if (mode === 'light') {
    root.classList.remove('dark');
  } else {
    const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
    root.classList.toggle('dark', prefersDark);
  }
}
