// Pure helpers of the dips and peaks template: no JSX, so `node --test` can load them.
import { fold } from "../seller/tableLogic.ts";
import { byNumericText } from "./helpers.ts";
import type { IntelCategory, StockpileRow, StockpileSignal } from "./types";

export type StockpileSort = "deepestDip" | "highestPeak" | "devPct" | "volume" | "price";

export type StockpileFilter = {
  query: string;
  signal: "all" | StockpileSignal;
  category: "all" | IntelCategory;
  vaulted: "all" | "vaulted" | "open";
  onlyOwned: boolean;
  sortBy: StockpileSort;
};

const STOCKPILE_KEYS: Record<StockpileSort, (row: StockpileRow) => number> = {
  // The z-score, not the percentage: 10% is a lot for an item that never moves.
  deepestDip: r => -r.z_score,
  highestPeak: r => r.z_score,
  devPct: r => Math.abs(r.dev_pct),
  volume: r => r.avg_daily_vol,
  price: r => r.latest_price,
};

function sortStockpile(rows: StockpileRow[], sortBy: StockpileSort): StockpileRow[] {
  const key = STOCKPILE_KEYS[sortBy];
  return rows.sort((a, b) => key(b) - key(a) || byNumericText(a.name, b.name));
}

export function filterStockpileSignals(rows: StockpileRow[], filter: StockpileFilter): StockpileRow[] {
  const wanted = fold(filter.query.trim());
  return sortStockpile(rows.filter(r => (filter.signal === "all" || r.signal === filter.signal)
    && (filter.category === "all" || r.category === filter.category)
    && (filter.vaulted === "all" || r.vaulted === (filter.vaulted === "vaulted"))
    && (!filter.onlyOwned || r.owned > 0)
    && (!wanted || fold(r.name).includes(wanted))), filter.sortBy);
}

export type StockpileSummary = {
  /** The deepest "strongBuy"; a "buyDip" only if there is none. */
  bestDip: StockpileRow | null;
  /** The deepest dip that can no longer be farmed. */
  vaultedDip: StockpileRow | null;
  bestPeak: StockpileRow | null;
  /** Items in the inventory that are at their peak, the highest first. */
  ownedPeaks: StockpileRow[];
  /** What the copies of those sell for at the latest price. */
  ownedPeakValue: number;
  /** Rows with at least one copy in the inventory, whatever the signal. */
  ownedRows: number;
};

export function summarizeStockpileSignals(rows: StockpileRow[]): StockpileSummary {
  const dips = sortStockpile(rows.filter(r => r.signal === "strongBuy" || r.signal === "buyDip"), "deepestDip");
  const peaks = sortStockpile(rows.filter(r => r.signal === "sellPeak"), "highestPeak");
  const ownedPeaks = peaks.filter(r => r.owned > 0);
  return {
    bestDip: dips.find(r => r.signal === "strongBuy") ?? dips[0] ?? null,
    vaultedDip: dips.find(r => r.vaulted) ?? null,
    bestPeak: peaks[0] ?? null,
    ownedPeaks,
    ownedPeakValue: ownedPeaks.reduce((sum, r) => sum + r.owned * r.latest_price, 0),
    ownedRows: rows.filter(r => r.owned > 0).length,
  };
}
