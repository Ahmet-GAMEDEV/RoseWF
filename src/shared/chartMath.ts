// Pure sums behind the price charts: no JSX, so `node --test` can load them.

export type ChartPoint = {
  /** "2026-12-25". */
  date: string;
  price: number;
  volume: number;
};

export type ChartStats = {
  min: number;
  max: number;
  last: number;
  /** The last price against the first, in percent. */
  changePct: number;
  /** One value per point; `null` until the window is full. */
  sma: (number | null)[];
  /** Days in the moving average. */
  maWindow: number;
  support: number;
  resistance: number;
  maxVolume: number;
};

/** Trailing mean of `window` values, `null` until that many are there. */
export function movingAverage(values: number[], window: number): (number | null)[] {
  const size = Math.max(1, Math.floor(window) || 1);
  return values.map((_, i) =>
    i + 1 < size ? null : values.slice(i + 1 - size, i + 1).reduce((sum, v) => sum + v, 0) / size);
}

/** Linear interpolation between the two nearest ranks; `p` from 0 to 1, as in intel.rs. */
export function percentile(sortedAsc: number[], p: number): number {
  if (sortedAsc.length === 0) return 0;
  const last = sortedAsc.length - 1;
  const rank = Math.min(Math.max(p, 0), 1) * last;
  const low = Math.floor(rank);
  return sortedAsc[low] + (sortedAsc[Math.min(low + 1, last)] - sortedAsc[low]) * (rank - low);
}

/** Support is the 20th percentile of the prices, resistance the 80th. */
export function supportResistance(prices: number[]): { support: number; resistance: number; min: number; max: number } {
  const sorted = prices.filter(Number.isFinite).sort((a, b) => a - b);
  return {
    support: percentile(sorted, 0.2),
    resistance: percentile(sorted, 0.8),
    min: sorted[0] ?? 0,
    max: sorted[sorted.length - 1] ?? 0,
  };
}

/** Without `maWindow`: a week, or three days when there are fewer than two weeks. */
export function computeChartStats(points: ChartPoint[], maWindow = points.length >= 14 ? 7 : 3): ChartStats {
  const prices = points.map(p => p.price);
  const first = prices[0] ?? 0;
  const last = prices[prices.length - 1] ?? 0;
  return {
    ...supportResistance(prices),
    last,
    changePct: first > 0 ? ((last - first) / first) * 100 : 0,
    sma: movingAverage(prices, maWindow),
    maWindow,
    maxVolume: points.reduce((most, p) => Math.max(most, p.volume), 0),
  };
}

/**
 * Where each day lies across the chart, 0 to 1, and how wide a day is. A day
 * without sales leaves a gap. Dates that cannot be read are spread evenly.
 */
export function dayPositions(dates: string[]): { positions: number[]; dayWidth: number } {
  const days = dates.map(d => Date.parse(`${d}T00:00:00Z`) / 86_400_000);
  const usable = days.every((d, i) => Number.isFinite(d) && (i === 0 || d > days[i - 1]));
  const at = usable ? days.map(d => d - days[0]) : dates.map((_, i) => i);
  const count = (at[at.length - 1] ?? 0) + 1;
  return { positions: at.map(d => (d + 0.5) / count), dayWidth: 1 / count };
}

/** The index whose position is closest to `x`; -1 without any. */
export function nearestIndex(positions: number[], x: number): number {
  let best = -1;
  positions.forEach((p, i) => {
    if (best < 0 || Math.abs(p - x) < Math.abs(positions[best] - x)) best = i;
  });
  return best;
}

/**
 * The price axis. Live prices widen it by at most half the span of the history,
 * so that one absurd order cannot flatten the line.
 */
export function priceDomain(min: number, max: number, live: number[] = []): { low: number; high: number } {
  const span = Math.max(max - min, max * 0.05, 1);
  const low = Math.max(Math.min(min, ...live), min - span / 2);
  const high = Math.min(Math.max(max, ...live), max + span / 2);
  return { low: Math.max(0, low - span * 0.08), high: high + span * 0.08 };
}

/** Moves labels apart to at least `gap`, inside 0 to `height`. Keeps the input's order. */
export function spreadLabels(tops: number[], gap: number, height: number): number[] {
  const order = tops.map((_, i) => i).sort((a, b) => tops[a] - tops[b]);
  const placed = [...tops];
  let floor = 0;
  for (const i of order) {
    placed[i] = Math.max(placed[i], floor);
    floor = placed[i] + gap;
  }
  let ceiling = height;
  for (const i of order.reverse()) {
    placed[i] = Math.min(placed[i], ceiling);
    ceiling = placed[i] - gap;
  }
  return placed;
}
