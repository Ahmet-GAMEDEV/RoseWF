// Pure helpers for the item popup: no JSX, so `node --test` can load them.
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

/** The message to the owner of an order. Stays English: the other player reads it. */
export function orderWhisper(o: WfmPublicOrder, type: "sell" | "buy", itemName: string): string {
  const action = type === "sell" ? "buy" : "sell";
  const variant = [o.rank != null ? `rank ${o.rank}` : null, o.subtype].filter(Boolean).join(", ");
  const name = variant ? `${itemName} (${variant})` : itemName;
  return `/w ${o.user.ingameName} Hi! I want to ${action}: "${name}" for ${o.platinum} platinum. (warframe.market)`;
}
