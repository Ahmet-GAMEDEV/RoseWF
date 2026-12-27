// Pure helpers of the syndicate and Baro template: no JSX, so `node --test` can load them.
import { fold } from "../seller/tableLogic.ts";
import { byText } from "./helpers.ts";
import type { BaroItemRow, DucanatorRow, SyndicateKind, SyndicateOfferRow } from "./types";

// ─── Syndicates ───────────────────────────────────────────────────────────────

export type Syndicate = { id: string; label: string; group: "main" | "extra" };

export const SYNDICATES: readonly Syndicate[] = [
  { id: "steel_meridian", label: "Steel Meridian", group: "main" },
  { id: "arbiters_of_hexis", label: "Arbiters of Hexis", group: "main" },
  { id: "cephalon_suda", label: "Cephalon Suda", group: "main" },
  { id: "perrin_sequence", label: "The Perrin Sequence", group: "main" },
  { id: "red_veil", label: "Red Veil", group: "main" },
  { id: "new_loka", label: "New Loka", group: "main" },
  { id: "simaris", label: "Cephalon Simaris", group: "extra" },
  { id: "kahl", label: "Kahl (Archon Modları)", group: "extra" },
];

/** The remembered choice. Anything unreadable or unknown is dropped: an id without a chip could not be unticked. */
export function parseSyndicates(raw: string | null): string[] {
  try {
    const saved: unknown = JSON.parse(raw ?? "[]");
    return Array.isArray(saved) ? SYNDICATES.map(s => s.id).filter(id => saved.includes(id)) : [];
  } catch {
    return [];
  }
}

export type SyndicateSort = "price" | "platPer25k" | "score" | "volume";

export type SyndicateFilter = {
  query: string;
  /** Empty is every syndicate. */
  syndicates: string[];
  kind: "all" | SyndicateKind;
  liquidity: "all" | "high" | "mediumPlus";
  sortBy: SyndicateSort;
};

const SYNDICATE_KEYS: Record<SyndicateSort, (row: SyndicateOfferRow) => number> = {
  price: r => r.median,
  platPer25k: r => r.plat_per_25k,
  score: r => r.plat_per_25k * Math.sqrt(r.daily_volume),
  volume: r => r.daily_volume,
};

/** Matches the item or its warframe. Highest first. */
export function filterSyndicateOffers(rows: SyndicateOfferRow[], filter: SyndicateFilter): SyndicateOfferRow[] {
  const wanted = fold(filter.query.trim());
  const key = SYNDICATE_KEYS[filter.sortBy];
  return rows
    .filter(r => (filter.syndicates.length === 0 || r.syndicates.some(id => filter.syndicates.includes(id)))
      && (filter.kind === "all" || r.kind === filter.kind)
      && (filter.liquidity === "all"
        || (filter.liquidity === "mediumPlus" ? r.liquidity !== "low" : r.liquidity === filter.liquidity))
      && (!wanted || fold(r.name).includes(wanted) || (r.warframe != null && fold(r.warframe).includes(wanted))))
    .sort((a, b) => key(b) - key(a) || byText(a.name, b.name));
}

export type SyndicateSummary = {
  priciest: SyndicateOfferRow | null;
  /** Most platinum per standing among those that sell at a fair pace; a slow one only if there is no other. */
  efficient: SyndicateOfferRow | null;
  fastest: SyndicateOfferRow | null;
};

/** Of everything the chosen syndicates sell, whatever the other filters. */
export function summarizeSyndicateOffers(rows: SyndicateOfferRow[], syndicates: string[]): SyndicateSummary {
  const sorted = (sortBy: SyndicateSort) =>
    filterSyndicateOffers(rows, { query: "", syndicates, kind: "all", liquidity: "all", sortBy });
  // 0 marks what is not paid in standing (Kahl's Stock).
  const efficient = sorted("platPer25k").filter(r => r.plat_per_25k > 0);
  return {
    priciest: sorted("price")[0] ?? null,
    efficient: efficient.find(r => r.liquidity !== "low") ?? efficient[0] ?? null,
    fastest: sorted("volume")[0] ?? null,
  };
}

// ─── Baro Ki'Teer and ducats ──────────────────────────────────────────────────

/** Keeps the backend's order. */
export function filterBaroItems(rows: BaroItemRow[], onlyTradable: boolean, onlyMissing: boolean): BaroItemRow[] {
  return rows.filter(r => (!onlyTradable || r.tradable) && (!onlyMissing || r.owned === 0));
}

export const DUCAT_BANDS = [100, 65, 45, 25, 15] as const;

export type DucanatorSort = "ducatsPerPlat" | "volume" | "price" | "ducats";

export type DucanatorFilter = {
  query: string;
  /** null is every band. */
  ducats: number | null;
  onlyOwned: boolean;
  sortBy: DucanatorSort;
};

const DUCANATOR_KEYS: Record<DucanatorSort, (row: DucanatorRow) => number> = {
  ducatsPerPlat: r => r.ducats_per_plat,
  volume: r => r.daily_volume,
  price: r => r.median,
  ducats: r => r.ducats,
};

/** Highest first; equal rows by what a platinum buys, as a ducat band is all ties. */
export function filterDucanator(rows: DucanatorRow[], filter: DucanatorFilter): DucanatorRow[] {
  const wanted = fold(filter.query.trim());
  const key = DUCANATOR_KEYS[filter.sortBy];
  return rows
    .filter(r => (filter.ducats == null || r.ducats === filter.ducats)
      && (!filter.onlyOwned || r.owned > 0)
      && (!wanted || fold(r.name).includes(wanted)))
    .sort((a, b) => key(b) - key(a) || b.ducats_per_plat - a.ducats_per_plat || byText(a.name, b.name));
}

/** As `LIQUID_MEDIUM_PER_DAY` in intel.rs. */
const LIQUID_PER_DAY = 1.5;

export type DucanatorSummary = {
  /** Most ducats per platinum among the liquid parts; a slow one only if there is no other. */
  best: DucanatorRow | null;
  liquid: number;
  /** Rows with at least one copy in the inventory. */
  ownedRows: number;
};

export function summarizeDucanator(rows: DucanatorRow[]): DucanatorSummary {
  const sorted = filterDucanator(rows, { query: "", ducats: null, onlyOwned: false, sortBy: "ducatsPerPlat" });
  const liquid = sorted.filter(r => r.daily_volume >= LIQUID_PER_DAY);
  return { best: liquid[0] ?? sorted[0] ?? null, liquid: liquid.length, ownedRows: rows.filter(r => r.owned > 0).length };
}

/** The two largest units until `iso`: "2 gün 5 sa", "4 sa 18 dk", "12 dk". "—" once it has passed. */
export function formatCountdown(iso: string | null, nowMs: number): string {
  const left = iso == null ? NaN : Date.parse(iso) - nowMs;
  if (!(left > 0)) return "—";
  const minutes = Math.floor(left / 60_000);
  const hours = Math.floor(minutes / 60);
  if (hours >= 24) return `${Math.floor(hours / 24)} gün ${hours % 24} sa`;
  if (hours > 0) return `${hours} sa ${minutes % 60} dk`;
  return minutes > 0 ? `${minutes} dk` : "1 dk'dan az";
}
