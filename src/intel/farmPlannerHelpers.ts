// Pure helpers of the platinum per hour planner: no JSX, so `node --test` can load them.
import { fold } from "../seller/tableLogic.ts";

/** As `MissionDropSummary` in intel.rs. */
export interface MissionDropSummary {
  name: string;
  slug: string | null;
  /** Percent. */
  chance: number;
  value: number;
  rotation: string | null;
}

/** As `MissionFarmRow` in intel.rs. One node may have several rows, one per cycle. */
export interface MissionFarmRow {
  node: string;
  game_mode: string;
  cycle_label: string;
  est_minutes: number;
  ev_sealed: number;
  ev_radshare: number;
  plat_per_hour_sealed: number;
  plat_per_hour_radshare: number;
  top_drops: MissionDropSummary[];
}

/** Whether a relic counts as sold sealed or as opened in a radiant squad of four. */
export type RelicPricingMode = 'sealed' | 'radshare';
/** Multiplies the estimated minutes: below 1 is a faster player. */
export type SpeedPreset = 0.7 | 1.0 | 1.3;
export type FarmSort = 'platPerHour' | 'evPerRun' | 'estMinutes';

export type MissionFarmFilter = {
  query: string;
  /** "all" is every mode. */
  gameMode: string;
  mode: RelicPricingMode;
  speedFactor: number;
  sortBy: FarmSort;
};

export type MissionFarmSummary = {
  bestHourly: MissionFarmRow | null;
  corruptedVault: MissionFarmRow | null;
  bestQuickRun: MissionFarmRow | null;
};

/** The longest run that still counts as a quick one. */
export const QUICK_RUN_MINUTES = 3;

/** Never zero, so that the hourly rate stays finite. */
export function effectiveMinutes(row: MissionFarmRow, speedFactor: number): number {
  return Math.max(row.est_minutes * speedFactor, 0.1);
}

export function effectiveEv(row: MissionFarmRow, mode: RelicPricingMode): number {
  return mode === 'radshare' ? row.ev_radshare : row.ev_sealed;
}

/** At a speed factor of 1 this is the backend's own `plat_per_hour_*`. */
export function effectivePlatPerHour(row: MissionFarmRow, mode: RelicPricingMode, speedFactor: number): number {
  return (effectiveEv(row, mode) / effectiveMinutes(row, speedFactor)) * 60;
}

/** Matches the node, the game mode or one of the rewards. Returns a new array. */
export function filterMissionFarms(rows: readonly MissionFarmRow[], filter: MissionFarmFilter): MissionFarmRow[] {
  const { gameMode, mode, speedFactor, sortBy } = filter;
  const wanted = fold(filter.query.trim());
  const order: Record<FarmSort, (a: MissionFarmRow, b: MissionFarmRow) => number> = {
    platPerHour: (a, b) => effectivePlatPerHour(b, mode, speedFactor) - effectivePlatPerHour(a, mode, speedFactor),
    evPerRun: (a, b) => effectiveEv(b, mode) - effectiveEv(a, mode),
    // The fastest first.
    estMinutes: (a, b) => effectiveMinutes(a, speedFactor) - effectiveMinutes(b, speedFactor),
  };
  const compare = order[sortBy];
  return rows
    .filter(r => (gameMode === 'all' || r.game_mode === gameMode)
      && (!wanted || fold(r.node).includes(wanted) || fold(r.game_mode).includes(wanted)
        || r.top_drops.some(d => fold(d.name).includes(wanted))))
    .sort((a, b) => compare(a, b) || a.node.localeCompare(b.node, "en"));
}

const isCorruptedVault = (row: MissionFarmRow) => row.game_mode === 'Corrupted Vault' || row.node.includes('Orokin Vault');

/** A farm that earns nothing is never a best one; the vault is reported whatever it earns. */
export function summarizeMissionFarms(
  rows: readonly MissionFarmRow[], mode: RelicPricingMode, speedFactor: number,
): MissionFarmSummary {
  const hourly = (row: MissionFarmRow) => effectivePlatPerHour(row, mode, speedFactor);
  const best = (found: readonly MissionFarmRow[]) =>
    found.reduce<MissionFarmRow | null>((top, row) => (top === null || hourly(row) > hourly(top) ? row : top), null);
  const earning = rows.filter(r => hourly(r) > 0);
  return {
    bestHourly: best(earning),
    corruptedVault: best(rows.filter(isCorruptedVault)),
    bestQuickRun: best(earning.filter(r => effectiveMinutes(r, speedFactor) <= QUICK_RUN_MINUTES)),
  };
}
