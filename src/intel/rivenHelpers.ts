// Pure helpers of the riven templates: no JSX, so `node --test` can load them.
import { cleanSingleLine } from "../seller/format.ts";
import { fold } from "../seller/tableLogic.ts";
import { byText } from "./helpers.ts";
import type { LiveRivenAuction, RivenMarketRow } from "./types";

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
    .sort((a, b) => (key(b) ?? -1) - (key(a) ?? -1) || byText(a.weapon, b.weapon));
}

/** The message to a riven seller. Only ever copied; the player pastes it. */
export function rivenWhisper(weapon: string, auction: LiveRivenAuction): string {
  const seller = cleanSingleLine(auction.owner_name ?? "");
  if (!seller) return "";
  const riven = cleanSingleLine(`${weapon} ${auction.name ?? ""}`);
  const price = auction.buyout_price ?? auction.starting_price;
  return `/w ${seller} Hi! I want to buy your ${riven} riven${price == null ? "" : ` for ${price} platinum`}. (warframe.market)`;
}
