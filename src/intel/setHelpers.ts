// Pure helpers of the set against parts template: no JSX, so `node --test` can load them.
import { fold } from "../seller/tableLogic.ts";
import { byText } from "./helpers.ts";
import type { SetArbitrageRow, SetVerdict } from "./types";

export type SetArbitrageSort = "absProfit" | "assemble" | "partOut" | "margin" | "liquidity" | "setPrice" | "completion";

export type SetArbitrageFilter = {
  query: string;
  verdict: "all" | SetVerdict;
  liquidity: "all" | "high" | "mediumPlus" | "low";
  vaulted: "all" | "vaulted" | "open";
  onlyOwned: boolean;
  sortBy: SetArbitrageSort;
};

/** Share of the set's part copies already in the inventory, 0 to 1. */
const completion = (row: SetArbitrageRow) => (row.total_part_copies > 0 ? row.owned_copies / row.total_part_copies : 0);

const SET_KEYS: Record<SetArbitrageSort, (row: SetArbitrageRow) => number> = {
  absProfit: r => Math.abs(r.diff),
  assemble: r => r.diff,
  partOut: r => -r.diff,
  margin: r => r.margin_pct,
  liquidity: r => r.bottleneck_daily_vol,
  setPrice: r => r.set_price,
  completion,
};

const byName = (a: SetArbitrageRow, b: SetArbitrageRow) => byText(a.name, b.name);

/** Matches the set or one of its parts. Highest first. */
export function filterSetArbitrage(rows: SetArbitrageRow[], filter: SetArbitrageFilter): SetArbitrageRow[] {
  const wanted = fold(filter.query.trim());
  const key = SET_KEYS[filter.sortBy];
  return rows
    .filter(r => (filter.verdict === "all" || r.verdict === filter.verdict)
      && (filter.liquidity === "all"
        || (filter.liquidity === "mediumPlus" ? r.liquidity !== "low" : r.liquidity === filter.liquidity))
      && (filter.vaulted === "all" || r.vaulted === (filter.vaulted === "vaulted"))
      && (!filter.onlyOwned || r.owned_copies > 0)
      && (!wanted || fold(r.name).includes(wanted) || r.parts.some(p => fold(p.name).includes(wanted))))
    .sort((a, b) => key(b) - key(a) || byName(a, b));
}

export type SetArbitrageSummary = {
  bestAssemble: SetArbitrageRow | null;
  bestPartOut: SetArbitrageRow | null;
  /** Sets worth assembling or parting out. */
  opportunities: number;
  /** Sets with at least one part in the inventory. */
  ownedSets: number;
  /** The one of those closest to complete, then cheapest to finish. */
  nearest: SetArbitrageRow | null;
};

/** The widest gap among those that sell at a fair pace; a slow one only if there is no other. */
function bestSet(rows: SetArbitrageRow[], verdict: SetVerdict): SetArbitrageRow | null {
  const found = rows.filter(r => r.verdict === verdict);
  const liquid = found.filter(r => r.liquidity !== "low");
  return (liquid.length > 0 ? liquid : found)
    .sort((a, b) => Math.abs(b.diff) - Math.abs(a.diff) || byName(a, b))[0] ?? null;
}

export function summarizeSetArbitrage(rows: SetArbitrageRow[]): SetArbitrageSummary {
  const owned = rows.filter(r => r.owned_copies > 0)
    .sort((a, b) => completion(b) - completion(a) || a.missing_cost - b.missing_cost || byName(a, b));
  return {
    bestAssemble: bestSet(rows, "assemble"),
    bestPartOut: bestSet(rows, "partOut"),
    opportunities: rows.filter(r => r.verdict !== "fair").length,
    ownedSets: owned.length,
    nearest: owned[0] ?? null,
  };
}
