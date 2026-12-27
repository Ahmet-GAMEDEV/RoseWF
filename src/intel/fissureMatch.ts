// Which of the live void fissures pays the most for the relics at hand.
// The types mirror the answer of the Tauri command `live_world_load`.
import { byNumericText } from "./helpers.ts";
import type { RelicAdvisorRow } from "./types";

export type FissureSpeedTag = "fast" | "medium" | "slow";

export interface LiveFissure {
  id: string;
  node: string;
  mission_type: string;
  /** "Lith" | "Meso" | "Neo" | "Axi" | "Requiem" | "Omnia" */
  tier: string;
  /** 1..6 */
  tier_num: number;
  enemy: string;
  /** ISO 8601. */
  expiry: string | null;
  /** Steel Path. */
  is_hard: boolean;
  /** Railjack Void Storm. */
  is_storm: boolean;
  est_minutes: number;
  speed_tag: FissureSpeedTag;
}

export interface WorldCycle {
  /** "cetus" | "vallis" | "cambion" | "zariman" */
  id: string;
  name: string;
  /** "night" | "day" | "warm" | "cold" | "fass" | "vome" | "grineer" | "corpus" */
  state: string;
  /** The state as shown to the player. */
  state_label: string;
  /** The state worth playing for, such as night on Cetus. */
  is_bonus: boolean;
  expiry: string | null;
}

export interface LiveWorldState {
  fetched_at: string;
  fissures: LiveFissure[];
  cycles: WorldCycle[];
  notes: string[];
}

export type FissureValueMode = "radshare" | "soloIntact" | "ducats";
export type SteelPathFilter = "all" | "normal" | "sp";

export interface FissureMatchOptions {
  onlyOwned: boolean;
  mode: FissureValueMode;
  includeStorm: boolean;
  steelPath: SteelPathFilter;
  /** "all" or one of the tiers of a fissure. */
  tier: string;
  /** Now, unless given. */
  nowMs?: number;
}

export interface MatchedRelicPick {
  relic: RelicAdvisorRow;
  /** Platinum or ducats, by the mode. */
  valuePerRun: number;
  ownedTotal: number;
  usedCatalogFallback: boolean;
}

export interface MatchedFissure {
  fissure: LiveFissure;
  /** At `nowMs` of the options. */
  remainingSec: number | null;
  /** The best three. */
  topRelics: MatchedRelicPick[];
  bestValuePerRun: number;
  /** Platinum or ducats per hour, by the mode. */
  estPerHour: number;
  /** Copies in the inventory that this fissure opens. */
  ownedMatchCount: number;
  /** Nothing owned fits, so the picks come from all relics. */
  usedCatalogFallback: boolean;
}

const TOP_RELICS = 3;

/** An Omnia fissure opens every relic but Requiem. */
export function acceptedTiers(fissureTier: string): string[] {
  return fissureTier.toLowerCase() === "omnia" ? ["Lith", "Meso", "Neo", "Axi"] : [fissureTier];
}

export function relicValueForMode(relic: RelicAdvisorRow, mode: FissureValueMode): number {
  switch (mode) {
    case "radshare": return relic.radshare_ev;
    case "soloIntact": return relic.solo_intact_ev;
    case "ducats": return relic.solo_intact_ducats;
  }
}

export function remainingSeconds(expiry: string | null, nowMs: number): number | null {
  const end = expiry == null ? NaN : Date.parse(expiry);
  return Number.isFinite(end) ? Math.floor((end - nowMs) / 1000) : null;
}

/** "1m 35s" is minutes and seconds; from an hour on, "1h 2m" is hours and minutes. */
export function formatRemaining(seconds: number | null): string {
  if (seconds === null) return "—";
  if (seconds <= 0) return "Ended";
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m ${Math.floor(seconds % 60)}s`;
  return `${Math.floor(seconds / 3600)}h ${Math.floor((seconds % 3600) / 60)}m`;
}

type TierPicks = Pick<MatchedFissure, "topRelics" | "ownedMatchCount" | "usedCatalogFallback">;

function pickRelics(relics: RelicAdvisorRow[], fissureTier: string, { onlyOwned, mode }: FissureMatchOptions): TierPicks {
  const tiers = acceptedTiers(fissureTier).map(t => t.toLowerCase());
  const candidates = relics.filter(r => tiers.includes(r.tier.toLowerCase()));
  const owned = candidates.filter(r => r.owned.total > 0);
  const usedCatalogFallback = !onlyOwned && owned.length === 0 && candidates.length > 0;
  const topRelics = (usedCatalogFallback ? candidates : owned)
    .map(relic => ({ relic, valuePerRun: relicValueForMode(relic, mode), ownedTotal: relic.owned.total, usedCatalogFallback }))
    .filter(pick => pick.valuePerRun > 0)
    .sort((a, b) => b.valuePerRun - a.valuePerRun || b.ownedTotal - a.ownedTotal
      || byNumericText(a.relic.name, b.relic.name))
    .slice(0, TOP_RELICS);
  return { topRelics, ownedMatchCount: owned.reduce((sum, r) => sum + r.owned.total, 0), usedCatalogFallback };
}

/** The open fissures that pass the filters, the best hourly rate first. */
export function matchFissuresWithRelics(
  fissures: LiveFissure[], relics: RelicAdvisorRow[], opts: FissureMatchOptions,
): MatchedFissure[] {
  const nowMs = opts.nowMs ?? Date.now();
  const wantedTier = opts.tier.toLowerCase();
  // Dozens of fissures share a handful of tiers.
  const byTier = new Map<string, TierPicks>();
  const picksFor = (tier: string) => {
    const key = tier.toLowerCase();
    let picks = byTier.get(key);
    if (!picks) byTier.set(key, picks = pickRelics(relics, tier, opts));
    return picks;
  };

  const matched: MatchedFissure[] = [];
  for (const fissure of fissures) {
    const remainingSec = remainingSeconds(fissure.expiry, nowMs);
    if (remainingSec !== null && remainingSec <= 0) continue;
    if (!opts.includeStorm && fissure.is_storm) continue;
    if (opts.steelPath !== "all" && fissure.is_hard !== (opts.steelPath === "sp")) continue;
    if (wantedTier !== "all" && fissure.tier.toLowerCase() !== wantedTier) continue;
    const picks = picksFor(fissure.tier);
    const bestValuePerRun = picks.topRelics[0]?.valuePerRun ?? 0;
    const estPerHour = fissure.est_minutes > 0 && bestValuePerRun > 0 ? (bestValuePerRun / fissure.est_minutes) * 60 : 0;
    matched.push({ fissure, remainingSec, ...picks, bestValuePerRun, estPerHour });
  }
  return matched.sort((a, b) => b.estPerHour - a.estPerHour
    || a.fissure.est_minutes - b.fissure.est_minutes
    || (b.remainingSec ?? 0) - (a.remainingSec ?? 0));
}

/** Expects the order of `matchFissuresWithRelics`. */
export function bestFissureNow(matched: MatchedFissure[]): MatchedFissure | null {
  return matched.find(m => m.estPerHour > 0) ?? matched[0] ?? null;
}
