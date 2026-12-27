// Pure helpers for the item popup: no JSX, so `node --test` can load them.
import type { ChartPoint } from "../shared/chartMath";
import type { WfmPublicOrder, WfmStatPoint } from "../types/market";

/** The subtype to show: the wanted one if the item has it, else the first. */
export function pickSubtype(subtypes: string[], wanted?: string): string | null {
  return wanted && subtypes.includes(wanted) ? wanted : subtypes[0] ?? null;
}

/** Whole platinum for one unit; bulk orders are priced per bundle. */
export function unitPrice(o: Pick<WfmPublicOrder, "platinum" | "perTrade">): number {
  return Math.max(1, Math.round(o.platinum / (o.perTrade || 1)));
}

/** Statistics mix every subtype of an item; keep the shown one. */
export function statsFor(stats: WfmStatPoint[], subtype: string | null): WfmStatPoint[] {
  return subtype ? stats.filter(s => !s.subtype || s.subtype === subtype) : stats;
}

/** The best unit price of a player who can trade right now. Orders come best first. */
export function bestIngame(orders: WfmPublicOrder[] | undefined): number | null {
  const order = orders?.find(o => o.user.status === "ingame");
  return order ? unitPrice(order) : null;
}

/**
 * One chart point a day, oldest first, for the last `days` calendar days up to
 * the newest sale. Ranks sell at very different prices, so only one is charted:
 * `rank`, or the nearest one with statistics. That one is returned too, `null`
 * for an item without ranks.
 */
export function chartPoints(stats: WfmStatPoint[], days: number, rank: number | null): { points: ChartPoint[]; rank: number | null } {
  const sold = stats.filter(s => s.datetime && s.median > 0 && s.volume > 0);
  const wanted = rank ?? 0;
  const shown = sold.reduce<number | null>((best, s) =>
    s.mod_rank != null && (best == null || Math.abs(s.mod_rank - wanted) < Math.abs(best - wanted)) ? s.mod_rank : best, null);

  const byDay = new Map<string, ChartPoint>();
  for (const s of sold) {
    if (s.mod_rank != null && s.mod_rank !== shown) continue;
    const date = s.datetime.slice(0, 10);
    const seen = byDay.get(date);
    const volume = s.volume + (seen?.volume ?? 0);
    byDay.set(date, { date, price: (s.median * s.volume + (seen ? seen.price * seen.volume : 0)) / volume, volume });
  }
  const points = [...byDay.values()].sort((a, b) => a.date.localeCompare(b.date));
  const newest = Date.parse(points[points.length - 1]?.date ?? "");
  // Dates alone parse as UTC, so every day is exactly this long.
  return { points: points.filter(p => newest - Date.parse(p.date) < days * 86_400_000), rank: shown };
}

/** What `rank` sold for on the last two days, by volume; null without statistics of that very rank. */
export function recentMedian(stats: WfmStatPoint[], rank: number): number | null {
  const { points, rank: shown } = chartPoints(stats, 2, rank);
  if (points.length === 0 || (shown != null && shown !== rank)) return null;
  const volume = points.reduce((sum, p) => sum + p.volume, 0);
  return points.reduce((sum, p) => sum + p.price * p.volume, 0) / volume;
}

/** warframe.market takes whole numbers from 1 up only. */
export const isListable = (platinum: number, quantity: number): boolean =>
  [platinum, quantity].every(n => Number.isInteger(n) && n >= 1);

/** The message to the owner of an order. Stays English: the other player reads it. */
export function orderWhisper(o: WfmPublicOrder, type: "sell" | "buy", itemName: string): string {
  const action = type === "sell" ? "buy" : "sell";
  const variant = [o.rank != null ? `rank ${o.rank}` : null, o.subtype].filter(Boolean).join(", ");
  const name = variant ? `${itemName} (${variant})` : itemName;
  return `/w ${o.user.ingameName} Hi! I want to ${action}: "${name}" for ${o.platinum} platinum. (warframe.market)`;
}
