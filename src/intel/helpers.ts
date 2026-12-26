// Pure helpers of the market guide: no JSX, so `node --test` can load them.
import { cleanSingleLine } from "../seller/format.ts";
import { fold } from "../seller/tableLogic.ts";
import type {
  CategoryShare, IntelCategory, LiveRivenAuction, ModFarmRow, PrimeFarmRow, RelicAdvisorRow, RelicVerdict,
  RivenMarketRow, SetArbitrageRow, SetVerdict, StockpileRow, StockpileSignal,
} from "./types";

// ─── Donut ────────────────────────────────────────────────────────────────────

/** A category keeps its colour whatever the metric or the window. */
export const CATEGORY_COLORS: Record<IntelCategory, string> = {
  arcane: "#338ced",
  primeSet: "#e76624",
  primePart: "#00a888",
  mod: "#d28e05",
  relic: "#e24d8b",
  riven: "#0aac23",
  other: "#6e7681",
};

export type Metric = "turnover" | "volume";

export type DonutSlice = {
  category: IntelCategory;
  label: string;
  color: string;
  value: number;
  /** Percent of the circle. */
  pct: number;
  /** Where the slice starts, in percent of the circle. */
  offset: number;
};

export function buildDonutSlices(shares: CategoryShare[], metric: Metric): DonutSlice[] {
  const found = shares.filter(s => Number.isFinite(s[metric]) && s[metric] > 0);
  const total = found.reduce((sum, s) => sum + s[metric], 0);
  let offset = 0;
  return found.map(s => {
    // Capped, so that rounding can never take the circle past 100.
    const pct = Math.min((s[metric] / total) * 100, 100 - offset);
    const slice = { category: s.category, label: s.label, color: CATEGORY_COLORS[s.category] ?? CATEGORY_COLORS.other, value: s[metric], pct, offset };
    offset += pct;
    return slice;
  });
}

// ─── Riven estimate ───────────────────────────────────────────────────────────

export type RivenEstimate = {
  min: number | null;
  typical: number | null;
  high: number | null;
  note: string;
};

/** As `stat_factor` in intel.rs: only the number of stats is judged. */
function statFactor(buffs: number, curses: number): number {
  if (buffs >= 3) return curses >= 1 ? 1.25 : 1.1;
  if (buffs === 2) return curses >= 1 ? 1.1 : 0.9;
  return 1;
}

/** The price band of any riven for a weapon, the same sum as `weapon_band` in intel.rs. */
export function estimateManualRiven(row: RivenMarketRow, rolled: boolean, buffs: number, curses: number): RivenEstimate {
  const unrolled = row.unrolled_median == null ? null : { median: row.unrolled_median, avg: row.unrolled_avg, rolled: false };
  const reroll = row.rolled_median == null ? null : { median: row.rolled_median, avg: row.rolled_avg, rolled: true };
  const base = rolled ? reroll ?? unrolled : unrolled ?? reroll;
  if (!base) return { min: null, typical: null, high: null, note: "Bu silah için DE haftalık verisi yok" };

  const factor = statFactor(buffs, curses);
  const typical = base.median * factor;
  const low = Math.min(Math.max(base.median * 0.6 * factor, row.min), typical);
  let high = (Math.max(base.avg ?? base.median, base.median) + row.stddev) * factor;
  if (row.max > 0) high = Math.min(high, row.max);
  const fallback = base.rolled === rolled ? "" : ` · ${rolled ? "rolled" : "unrolled"} verisi yok`;
  return {
    min: Math.round(low),
    typical: Math.round(typical),
    high: Math.round(Math.max(high, typical)),
    note: `DE haftalık veri · ${base.rolled ? "rolled" : "unrolled"} medyanı${fallback} · ${buffs}+/${curses}- çarpanı ×${factor} (stat kalitesi hesaba katılmaz)`,
  };
}

// ─── Lists ────────────────────────────────────────────────────────────────────

export const RIVEN_TYPES = ["Rifle", "Melee", "Pistol", "Shotgun", "Kitgun", "Zaw", "Archgun"] as const;

export type RivenSort = "headline" | "popularity" | "unrolled" | "rolled" | "max";

const RIVEN_KEYS: Record<RivenSort, (row: RivenMarketRow) => number | null> = {
  headline: r => r.headline_price,
  popularity: r => r.popularity,
  unrolled: r => r.unrolled_median,
  rolled: r => r.rolled_median,
  max: r => r.max,
};

/** Highest first, rows without the value last. `itemType` "" is every type. */
export function filterRivens(rows: RivenMarketRow[], query: string, itemType: string, sortBy: RivenSort): RivenMarketRow[] {
  const wanted = fold(query.trim());
  const key = RIVEN_KEYS[sortBy];
  return rows
    .filter(r => (!itemType || r.item_type.startsWith(`${itemType} `)) && (!wanted || fold(r.weapon).includes(wanted)))
    .sort((a, b) => (key(b) ?? -1) - (key(a) ?? -1) || a.weapon.localeCompare(b.weapon, "tr"));
}

/** Matches the part or one of its relics. Keeps the backend's order. */
export function filterPrimeFarms(rows: PrimeFarmRow[], query: string, onlyUnvaulted: boolean): PrimeFarmRow[] {
  const wanted = fold(query.trim());
  return rows.filter(r => (!onlyUnvaulted || !r.vaulted)
    && (!wanted || fold(r.name).includes(wanted) || r.relics.some(x => fold(x.relic_name).includes(wanted))));
}

export type ModSort = "score" | "price" | "volume";

const MOD_KEYS: Record<ModSort, (row: ModFarmRow) => number> = {
  // As `farm_score` in intel.rs.
  score: r => r.median * Math.sqrt(r.volume),
  price: r => r.median,
  volume: r => r.volume,
};

/** Matches the mod or one of the places it drops. */
export function filterModFarms(rows: ModFarmRow[], query: string, sortBy: ModSort): ModFarmRow[] {
  const wanted = fold(query.trim());
  const key = MOD_KEYS[sortBy];
  return rows
    .filter(r => !wanted || fold(r.name).includes(wanted) || r.sources.some(s => fold(s.location).includes(wanted)))
    .sort((a, b) => key(b) - key(a));
}

// ─── Relic advisor ────────────────────────────────────────────────────────────

export type RelicSort = "radshare" | "roi" | "sealed" | "soloRadiant" | "soloIntact" | "ducats" | "owned";

export type RelicFilter = {
  query: string;
  onlyOwned: boolean;
  /** "" is every era. */
  tier: string;
  vaulted: "all" | "vaulted" | "open";
  verdict: "all" | RelicVerdict;
  sortBy: RelicSort;
};

export const RELIC_TIERS = ["Lith", "Meso", "Neo", "Axi", "Requiem"];

const RELIC_KEYS: Record<RelicSort, (row: RelicAdvisorRow) => number | null> = {
  radshare: r => r.radshare_ev,
  roi: r => r.trace_gain_radshare,
  sealed: r => r.sealed_intact_price,
  soloRadiant: r => r.solo_radiant_ev,
  soloIntact: r => r.solo_intact_ev,
  ducats: r => r.solo_intact_ducats,
  owned: r => r.owned.total,
};

/** Matches the relic or one of its rewards. Highest first, rows without the value last. */
export function filterRelicAdvisor(rows: RelicAdvisorRow[], filter: RelicFilter): RelicAdvisorRow[] {
  const wanted = fold(filter.query.trim());
  const key = RELIC_KEYS[filter.sortBy];
  return rows
    .filter(r => (!filter.onlyOwned || r.owned.total > 0)
      && (!filter.tier || r.tier === filter.tier)
      && (filter.vaulted === "all" || r.vaulted === (filter.vaulted === "vaulted"))
      && (filter.verdict === "all" || r.verdict === filter.verdict)
      && (!wanted || fold(r.name).includes(wanted) || r.rewards.some(x => fold(x.name).includes(wanted))))
    .sort((a, b) => (key(b) ?? -Infinity) - (key(a) ?? -Infinity) || a.name.localeCompare(b.name, "tr", { numeric: true }));
}

export type OwnedRelicSummary = {
  total: number;
  intact: number;
  radiant: number;
  /** Everything sold unopened. Exceptional and flawless count at the intact price. */
  sealedValue: number;
  /** Every relic refined to radiant and run in a squad of four. */
  radsharePotential: number;
  /** The relic still worth refining the most. */
  bestRoi: RelicAdvisorRow | null;
};

export function summarizeOwnedRelics(rows: RelicAdvisorRow[]): OwnedRelicSummary {
  const sum: OwnedRelicSummary = { total: 0, intact: 0, radiant: 0, sealedValue: 0, radsharePotential: 0, bestRoi: null };
  for (const row of rows) {
    const { total, intact, radiant } = row.owned;
    if (total <= 0) continue;
    const plain = row.sealed_intact_price ?? 0;
    sum.total += total;
    sum.intact += intact;
    sum.radiant += radiant;
    sum.sealedValue += (total - radiant) * plain + radiant * (row.sealed_radiant_price ?? plain);
    sum.radsharePotential += total * row.radshare_ev;
    // A radiant relic has nothing left to refine.
    if (total > radiant && row.trace_gain_radshare > (sum.bestRoi?.trace_gain_radshare ?? 0)) sum.bestRoi = row;
  }
  return sum;
}

// ─── Set against parts ────────────────────────────────────────────────────────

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

const byName = (a: SetArbitrageRow, b: SetArbitrageRow) => a.name.localeCompare(b.name, "tr");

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

// ─── Dips and peaks ───────────────────────────────────────────────────────────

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
  return rows.sort((a, b) => key(b) - key(a) || a.name.localeCompare(b.name, "tr", { numeric: true }));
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

// ─── Text ─────────────────────────────────────────────────────────────────────

const whole = new Intl.NumberFormat("tr-TR", { maximumFractionDigits: 0 });
const oneDecimal = new Intl.NumberFormat("tr-TR", { maximumFractionDigits: 1 });
const known = (n: number | null | undefined): n is number => n != null && Number.isFinite(n);

export const formatPlat = (n: number | null | undefined) => (known(n) ? `${whole.format(n)}p` : "—");

/** "950", "12,3 B" (bin), "4,5 Mn" (milyon). */
export function formatCompact(n: number | null | undefined): string {
  if (!known(n)) return "—";
  const size = Math.abs(n);
  // From here on the thousands would round to "1.000 B".
  if (size >= 999_950) return `${oneDecimal.format(n / 1_000_000)} Mn`;
  if (size >= 1_000) return `${oneDecimal.format(n / 1_000)} B`;
  return whole.format(n);
}

/** A drop chance, already in percent: "%14.3", "%0.05". */
export const formatChance = (pct: number | null | undefined) =>
  known(pct) ? `%${Number(pct.toFixed(pct < 1 ? 2 : 1))}` : "—";

/** The message to a riven seller. Only ever copied; the player pastes it. */
export function rivenWhisper(weapon: string, auction: LiveRivenAuction): string {
  const seller = cleanSingleLine(auction.owner_name ?? "");
  if (!seller) return "";
  const riven = cleanSingleLine(`${weapon} ${auction.name ?? ""}`);
  const price = auction.buyout_price ?? auction.starting_price;
  return `/w ${seller} Hi! I want to buy your ${riven} riven${price == null ? "" : ` for ${price} platinum`}. (warframe.market)`;
}
