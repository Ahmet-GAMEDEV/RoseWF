// Pure helpers of the Endo and Vosfor template: no JSX, so `node --test` can load them.
import { fold } from "../seller/tableLogic.ts";
import { byText } from "./helpers.ts";
import type { ArcaneArbitrageRow, ArcanePackItem, ArcanePackRow, ArcaneVerdict, ModFlipRow, ModRarity } from "./types";

// ─── Endo: mods from rank 0 to the highest ────────────────────────────────────

export type ModFlipSort = "platPer1kEndo" | "flipProfit" | "valueScore" | "endoPerPlat" | "volume" | "r10Price";

export type ModFlipFilter = {
  query: string;
  /** Leaves out the mods that cost a million credits to trade. */
  hideHighTax: boolean;
  rarity: "all" | ModRarity;
  liquidity: "all" | "high" | "mediumPlus" | "low";
  sortBy: ModFlipSort;
};

const MOD_FLIP_KEYS: Record<ModFlipSort, (row: ModFlipRow) => number> = {
  platPer1kEndo: r => r.plat_per_1k_endo,
  flipProfit: r => r.flip_profit,
  valueScore: r => r.value_score,
  endoPerPlat: r => r.endo_per_plat,
  // The rank that has to be sold again.
  volume: r => r.r10_daily_vol,
  r10Price: r => r.r10_price,
};

/** Highest first. */
export function filterModFlips(rows: ModFlipRow[], filter: ModFlipFilter): ModFlipRow[] {
  const wanted = fold(filter.query.trim());
  const key = MOD_FLIP_KEYS[filter.sortBy];
  return rows
    .filter(r => (!filter.hideHighTax || !r.high_credit_tax)
      && (filter.rarity === "all" || r.rarity === filter.rarity)
      && (filter.liquidity === "all"
        || (filter.liquidity === "mediumPlus" ? r.liquidity !== "low" : r.liquidity === filter.liquidity))
      && (!wanted || fold(r.name).includes(wanted)))
    .sort((a, b) => key(b) - key(a) || byText(a.name, b.name));
}

/** The row with the highest value above 0. Rows without a value never win. */
function highest<T>(rows: T[], key: (row: T) => number | null): T | null {
  let best: T | null = null;
  let top = 0;
  for (const row of rows) {
    const value = key(row);
    if (value != null && value > top) { best = row; top = value; }
  }
  return best;
}

export type ModFlipSummary = {
  bestPlatPerEndo: ModFlipRow | null;
  bestFlip: ModFlipRow | null;
  bestEndoPerPlat: ModFlipRow | null;
};

/** The best flips are those that sell at a fair pace; a slow one only if there is no other. */
export function summarizeModFlips(rows: ModFlipRow[]): ModFlipSummary {
  const liquid = rows.filter(r => r.liquidity !== "low");
  const best = (key: (row: ModFlipRow) => number) => highest(liquid, key) ?? highest(rows, key);
  return {
    bestPlatPerEndo: best(MOD_FLIP_KEYS.platPer1kEndo),
    bestFlip: best(MOD_FLIP_KEYS.flipProfit),
    bestEndoPerPlat: best(MOD_FLIP_KEYS.endoPerPlat),
  };
}

// ─── Arcanes: rank 0 against the highest ──────────────────────────────────────

export type ArcaneSort = "vosforPerPlat" | "mergeProfit" | "r0Advantage" | "maxPrice" | "maxVolume";

export type ArcaneFilter = {
  query: string;
  verdict: "all" | ArcaneVerdict;
  maxRank: "all" | number;
  sortBy: ArcaneSort;
};

const ARCANE_KEYS: Record<ArcaneSort, (row: ArcaneArbitrageRow) => number | null> = {
  vosforPerPlat: r => r.vosfor_per_plat,
  mergeProfit: r => r.diff,
  r0Advantage: r => (r.diff == null ? null : -r.diff),
  maxPrice: r => r.max_price,
  maxVolume: r => r.max_daily_vol,
};

/** Highest first, rows without the value last. */
export function filterArcaneArbitrage(rows: ArcaneArbitrageRow[], filter: ArcaneFilter): ArcaneArbitrageRow[] {
  const wanted = fold(filter.query.trim());
  const key = ARCANE_KEYS[filter.sortBy];
  return rows
    .filter(r => (filter.verdict === "all" || r.verdict === filter.verdict)
      && (filter.maxRank === "all" || r.max_rank === filter.maxRank)
      && (!wanted || fold(r.name).includes(wanted)))
    .sort((a, b) => (key(b) ?? -Infinity) - (key(a) ?? -Infinity) || byText(a.name, b.name));
}

export type ArcaneSummary = {
  bestMerge: ArcaneArbitrageRow | null;
  bestSellR0: ArcaneArbitrageRow | null;
  cheapestVosfor: ArcaneArbitrageRow | null;
};

export function summarizeArcanes(rows: ArcaneArbitrageRow[]): ArcaneSummary {
  return {
    bestMerge: highest(rows.filter(r => r.verdict === "mergeSell"), ARCANE_KEYS.mergeProfit),
    bestSellR0: highest(rows.filter(r => r.verdict === "sellR0"), ARCANE_KEYS.r0Advantage),
    cheapestVosfor: highest(rows, ARCANE_KEYS.vosforPerPlat),
  };
}

// ─── Vosfor: Loid's arcane packs ──────────────────────────────────────────────

export const PACK_VOSFOR = 200;
const PACK_DRAWS = 3;
/** Keeps the endless series of recycled packs finite. As `MAX_RECYCLE` in endo_vosfor_data.rs. */
const MAX_RECYCLE = 0.9;

export type PackEv = {
  /** Platinum from the arcanes of one pack that are sold. */
  directEv: number;
  /** Share of the next pack that dissolving the others pays for. */
  recycleFraction: number;
  totalEv: number;
  platPer1kVosfor: number;
  /** Arcanes of the collection worth selling. */
  keptCount: number;
};

/** Sold when it is worth the threshold and moves fast enough; dissolved otherwise, as is one that never sold. */
export const sellsPackItem = (item: ArcanePackItem, dissolvePlat: number, minDailyVol: number) =>
  item.unit_price > 0 && item.unit_price >= dissolvePlat && item.daily_volume >= minDailyVol;

/**
 * What one pack brings in. The dissolved arcanes buy a fraction f of another
 * pack, that one f of a third, and so on: E·(1 + f + f² + …) = E / (1 − f).
 */
export function calcPackEv(items: ArcanePackItem[], dissolvePlat: number, minDailyVol: number): PackEv {
  let directEv = 0;
  let recycledVosfor = 0;
  let keptCount = 0;
  for (const item of items) {
    const expected = PACK_DRAWS * (item.drop_chance_pct / 100);
    if (sellsPackItem(item, dissolvePlat, minDailyVol)) {
      directEv += expected * item.unit_price;
      keptCount++;
    } else {
      recycledVosfor += expected * item.base_vosfor;
    }
  }
  const recycleFraction = Math.min(recycledVosfor / PACK_VOSFOR, MAX_RECYCLE);
  const totalEv = directEv / (1 - recycleFraction);
  return { directEv, recycleFraction, totalEv, platPer1kVosfor: totalEv * (1000 / PACK_VOSFOR), keptCount };
}

export type VosforRoi = {
  /** Null when no pack brings in anything. */
  bestPack: ArcanePackRow | null;
  bestEv: PackEv | null;
  /** The arcane that gives the most Vosfor for its price. */
  cheapestVosfor: ArcaneArbitrageRow | null;
  /** Platinum for the 200 Vosfor of a pack, bought as that arcane. */
  cost200: number | null;
  netPackRoiPct: number | null;
};

export function summarizeVosforRoi(
  packs: ArcanePackRow[], arcanes: ArcaneArbitrageRow[], dissolvePlat: number, minDailyVol: number,
): VosforRoi {
  const best = highest(
    packs.map(pack => ({ pack, ev: calcPackEv(pack.items, dissolvePlat, minDailyVol) })), x => x.ev.totalEv);
  const cheapestVosfor = highest(arcanes, ARCANE_KEYS.vosforPerPlat);
  const cost200 = cheapestVosfor?.vosfor_per_plat ? PACK_VOSFOR / cheapestVosfor.vosfor_per_plat : null;
  return {
    bestPack: best?.pack ?? null,
    bestEv: best?.ev ?? null,
    cheapestVosfor,
    cost200,
    netPackRoiPct: best && cost200 ? ((best.ev.totalEv - cost200) / cost200) * 100 : null,
  };
}
