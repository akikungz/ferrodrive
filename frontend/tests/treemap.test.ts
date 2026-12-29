import { describe, expect, it } from 'vitest';
import { computeTreemap } from '../src/utils/treemap';

describe('computeTreemap', () => {
  it('returns empty array for empty or non-positive inputs', () => {
    expect(computeTreemap([], 800, 400)).toEqual([]);
    expect(computeTreemap([{ id: 'a', label: 'A', value: 0 }], 800, 400)).toEqual([]);
    expect(computeTreemap([{ id: 'a', label: 'A', value: -10 }], 800, 400)).toEqual([]);
    expect(computeTreemap([{ id: 'a', label: 'A', value: 100 }], 0, 400)).toEqual([]);
  });

  it('fills entire bounds for a single item', () => {
    const rects = computeTreemap([{ id: 'only', label: 'Only', value: 42 }], 600, 300);
    expect(rects).toHaveLength(1);
    expect(rects[0].x).toBeCloseTo(0);
    expect(rects[0].y).toBeCloseTo(0);
    expect(rects[0].width).toBeCloseTo(600);
    expect(rects[0].height).toBeCloseTo(300);
  });

  it('conserves total area and stays inside bounds for multiple items', () => {
    const width = 1000;
    const height = 500;
    const items = [
      { id: 'a', label: 'A', value: 500 },
      { id: 'b', label: 'B', value: 300 },
      { id: 'c', label: 'C', value: 120 },
      { id: 'd', label: 'D', value: 80 },
      { id: 'zero', label: 'Zero', value: 0 },
    ];
    const rects = computeTreemap(items, width, height);
    expect(rects).toHaveLength(4);

    let areaSum = 0;
    for (const r of rects) {
      expect(Number.isFinite(r.x)).toBe(true);
      expect(Number.isFinite(r.y)).toBe(true);
      expect(r.width).toBeGreaterThan(0);
      expect(r.height).toBeGreaterThan(0);
      expect(r.x).toBeGreaterThanOrEqual(-1e-6);
      expect(r.y).toBeGreaterThanOrEqual(-1e-6);
      expect(r.x + r.width).toBeLessThanOrEqual(width + 1e-6);
      expect(r.y + r.height).toBeLessThanOrEqual(height + 1e-6);
      areaSum += r.width * r.height;
    }
    expect(areaSum).toBeCloseTo(width * height, 3);
  });
});
