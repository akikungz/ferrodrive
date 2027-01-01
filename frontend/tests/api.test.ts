import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  api,
  ApiError,
  CHUNK_SIZE,
  formatBytes,
  formatDate,
  parentPath,
  runChunkedUpload,
} from '../src/api';

describe('path and formatting helpers', () => {
  it('formats bytes cleanly', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1024)).toBe('1.0 KB');
    expect(formatBytes(1024 * 1024 * 2.5)).toBe('2.5 MB');
    expect(formatBytes(-5)).toBe('—');
  });

  it('formats valid and invalid dates', () => {
    expect(formatDate('')).toBe('—');
    expect(formatDate('not-a-date')).toBe('—');
    expect(formatDate('2026-06-15T10:30:00Z')).not.toBe('—');
  });

  it('computes parent paths safely', () => {
    expect(parentPath('/')).toBe('/');
    expect(parentPath('/Projects')).toBe('/');
    expect(parentPath('/Projects/2026/')).toBe('/Projects');
  });

  it('rejects non-200/401 or malformed responses from api.me()', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response(JSON.stringify({ error: 'Too many requests' }), { status: 429 }))
    );
    await expect(api.me()).rejects.toBeInstanceOf(ApiError);

    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response(JSON.stringify({ authenticated: false }), { status: 401 }))
    );
    await expect(api.me()).rejects.toThrow(/Malformed/);
  });
});

describe('runChunkedUpload', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('uploads an empty (0-byte) file as 1 chunk and completes', async () => {
    const fetchMock = vi.fn(async (url: string) => {
      if (url === '/api/uploads/init') {
        return new Response(JSON.stringify({ uploadId: 'up-empty', receivedChunks: [] }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }
      if (url === '/api/uploads/up-empty/chunk/0') {
        return new Response(JSON.stringify({ chunk: 0, size: 0 }), { status: 200 });
      }
      if (url === '/api/uploads/up-empty/complete') {
        return new Response(JSON.stringify({ path: '/empty.txt', size: 0 }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }
      throw new Error(`Unexpected URL: ${url}`);
    });
    vi.stubGlobal('fetch', fetchMock);

    const file = new File([], 'empty.txt', { type: 'text/plain' });
    const statuses: string[] = [];
    const result = await runChunkedUpload({
      file,
      targetDir: '/',
      signal: new AbortController().signal,
      onProgress: (_loaded, _total, status) => statuses.push(status),
    });

    expect(result).toEqual({ path: '/empty.txt', size: 0 });
    expect(statuses).toContain('assembling');
    expect(fetchMock).toHaveBeenCalledTimes(3);
  });

  it('retries a failed chunk upload once and completes multi-chunk upload', async () => {
    let chunk0Calls = 0;
    const fetchMock = vi.fn(async (url: string) => {
      if (url === '/api/uploads/init') {
        return new Response(JSON.stringify({ uploadId: 'up-1', receivedChunks: [] }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }
      if (url === '/api/uploads/up-1/chunk/0') {
        chunk0Calls++;
        if (chunk0Calls === 1) {
          return new Response(JSON.stringify({ error: 'transient glitch' }), {
            status: 500,
            headers: { 'Content-Type': 'application/json' },
          });
        }
        return new Response(JSON.stringify({ chunk: 0 }), { status: 200 });
      }
      if (url === '/api/uploads/up-1/chunk/1') {
        return new Response(JSON.stringify({ chunk: 1 }), { status: 200 });
      }
      if (url === '/api/uploads/up-1/complete') {
        return new Response(JSON.stringify({ path: '/big.bin', size: CHUNK_SIZE + 10 }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }
      throw new Error(`Unexpected URL: ${url}`);
    });
    vi.stubGlobal('fetch', fetchMock);

    const data = new Uint8Array(CHUNK_SIZE + 10);
    const file = new File([data], 'big.bin');
    const result = await runChunkedUpload({
      file,
      targetDir: '/',
      signal: new AbortController().signal,
      onProgress: () => {},
    });

    expect(chunk0Calls).toBe(2);
    expect(result.size).toBe(CHUNK_SIZE + 10);
  });

  it('cancels upload via DELETE when aborted before sending chunk', async () => {
    const controller = new AbortController();
    const calls: string[] = [];

    const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
      calls.push(`${init?.method || 'GET'} ${url}`);
      if (url === '/api/uploads/init') {
        controller.abort();
        return new Response(JSON.stringify({ uploadId: 'up-cancel', receivedChunks: [] }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }
      return new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      });
    });
    vi.stubGlobal('fetch', fetchMock);

    const file = new File(['hello'], 'cancel.txt');
    await expect(
      runChunkedUpload({
        file,
        targetDir: '/',
        signal: controller.signal,
        onProgress: () => {},
      })
    ).rejects.toThrow();

    expect(calls).toContain('DELETE /api/uploads/up-cancel');
  });

  it('does not retry non-retryable 507 quota errors', async () => {
    let chunkCalls = 0;
    vi.stubGlobal(
      'fetch',
      vi.fn(async (url: string) => {
        if (url === '/api/uploads/init') {
          return new Response(JSON.stringify({ uploadId: 'up-507', receivedChunks: [] }), {
            status: 201,
            headers: { 'Content-Type': 'application/json' },
          });
        }
        if (url === '/api/uploads/up-507/chunk/0') {
          chunkCalls++;
          return new Response(JSON.stringify({ error: 'Storage quota exceeded' }), {
            status: 507,
            headers: { 'Content-Type': 'application/json' },
          });
        }
        return new Response(JSON.stringify({ ok: true }), { status: 200 });
      })
    );

    const file = new File(['hello'], 'quota.txt');
    await expect(
      runChunkedUpload({
        file,
        targetDir: '/',
        signal: new AbortController().signal,
        onProgress: () => {},
      })
    ).rejects.toThrow(/quota/i);
    expect(chunkCalls).toBe(1);
  });
});
