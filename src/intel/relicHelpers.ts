// Pure helpers of the relic advisor: no JSX, so `node --test` can load them.
import { fold } from "../seller/tableLogic.ts";
import { byNumericText } from "./helpers.ts";
import type { RelicAdvisorRow, RelicVerdict } from "./types";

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
    .sort((a, b) => (key(b) ?? -Infinity) - (key(a) ?? -Infinity) || byNumericText(a.name, b.name));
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
