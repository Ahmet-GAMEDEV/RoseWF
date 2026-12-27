// Pure helpers of the prime part and mod farm templates: no JSX, so `node --test` can load them.
import { fold } from "../seller/tableLogic.ts";
import type { ModFarmRow, PrimeFarmRow } from "./types";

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
