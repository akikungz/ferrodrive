export interface TreemapInput<T = unknown> {
  id: string;
  label: string;
  value: number;
  data?: T;
}

export interface TreemapRect<T = unknown> {
  id: string;
  label: string;
  value: number;
  x: number;
  y: number;
  width: number;
  height: number;
  data?: T;
}

interface LayoutBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

function worstAspectRatio(row: Array<{ scaled: number }>, shortSide: number): number {
  if (row.length === 0 || shortSide <= 0) return Infinity;
  let sum = 0;
  let max = 0;
  let min = Infinity;
  for (const item of row) {
    sum += item.scaled;
    if (item.scaled > max) max = item.scaled;
    if (item.scaled < min) min = item.scaled;
  }
  if (sum <= 0 || min <= 0) return Infinity;
  const s2 = shortSide * shortSide;
  const sum2 = sum * sum;
  return Math.max((s2 * max) / sum2, sum2 / (s2 * min));
}

function layoutRow<T>(
  row: Array<TreemapInput<T> & { scaled: number }>,
  box: LayoutBox,
  out: TreemapRect<T>[]
): LayoutBox {
  const rowSum = row.reduce((acc, item) => acc + item.scaled, 0);
  if (rowSum <= 0 || box.w <= 0 || box.h <= 0) return box;

  if (box.w >= box.h) {
    const colWidth = rowSum / box.h;
    let y = box.y;
    for (const item of row) {
      const h = item.scaled / colWidth;
      out.push({
        id: item.id,
        label: item.label,
        value: item.value,
        x: box.x,
        y,
        width: colWidth,
        height: h,
        data: item.data,
      });
      y += h;
    }
    return { x: box.x + colWidth, y: box.y, w: Math.max(0, box.w - colWidth), h: box.h };
  } else {
    const rowHeight = rowSum / box.w;
    let x = box.x;
    for (const item of row) {
      const w = item.scaled / rowHeight;
      out.push({
        id: item.id,
        label: item.label,
        value: item.value,
        x,
        y: box.y,
        width: w,
        height: rowHeight,
        data: item.data,
      });
      x += w;
    }
    return { x: box.x, y: box.y + rowHeight, w: box.w, h: Math.max(0, box.h - rowHeight) };
  }
}

/**
 * Computes a Squarified Treemap layout inside `[0, width] x [0, height]`.
 * Zero external dependencies; filters out non-positive items.
 */
export function computeTreemap<T = unknown>(
  items: TreemapInput<T>[],
  width: number,
  height: number
): TreemapRect<T>[] {
  if (width <= 0 || height <= 0 || items.length === 0) return [];

  const valid = items
    .filter((i) => Number.isFinite(i.value) && i.value > 0)
    .sort((a, b) => b.value - a.value);

  if (valid.length === 0) return [];

  const totalValue = valid.reduce((acc, item) => acc + item.value, 0);
  const totalArea = width * height;
  if (totalValue <= 0 || totalArea <= 0) return [];

  const scaledItems = valid.map((item) => ({
    ...item,
    scaled: (item.value / totalValue) * totalArea,
  }));

  const out: TreemapRect<T>[] = [];
  let box: LayoutBox = { x: 0, y: 0, w: width, h: height };
  let row: Array<TreemapInput<T> & { scaled: number }> = [];

  for (const item of scaledItems) {
    if (row.length === 0) {
      row.push(item);
      continue;
    }
    const shortSide = Math.min(box.w, box.h);
    const currentWorst = worstAspectRatio(row, shortSide);
    const nextRow = [...row, item];
    const nextWorst = worstAspectRatio(nextRow, shortSide);
    if (nextWorst <= currentWorst) {
      row.push(item);
    } else {
      box = layoutRow(row, box, out);
      row = [item];
    }
  }

  if (row.length > 0) {
    layoutRow(row, box, out);
  }

  return out;
}
