// Manual listing audit: types shared with the Rust backend and reprice sums.
// No JSX, so `node --test` can load it.

export type AuditStatus = "undercut" | "underpriced" | "best" | "noCompetition";
export type RepriceMode = "beatBy1" | "matchBest";

export interface OrderAuditItem {
  orderId: string;
  slug: string;
  orderType: "sell" | "buy";
  myPrice: number;
  myQuantity: number;
  rank: number | null;
  subtype: string | null;
  bestCompetitor: number | null;
  secondCompetitor: number | null;
  competitorCount: number;
  status: AuditStatus;
  suggestedPrice: number | null;
  delta: number;
}

/** The price a reprice would set, or null when the order needs no update. */
export function targetPriceForMode(item: OrderAuditItem, mode: RepriceMode): number | null {
  const { bestCompetitor: best, myPrice, status } = item;
  if (status === "best" || status === "noCompetition" || best == null) return null;

  let target: number;
  if (mode === "matchBest") target = Math.max(1, best);
  else if (item.orderType === "buy") target = best + 1;
  // An underpriced listing is only ever raised.
  else target = status === "undercut" ? Math.max(1, best - 1) : Math.max(myPrice, best - 1);

  return target === myPrice ? null : target;
}

/** Units sold together. An order's `platinum` pays for all of them; audit prices are per unit. */
export const bundleSize = (order: { perTrade?: number | null }) => Math.max(1, order.perTrade ?? 1);

/** What a bulk "show" or "hide" has to touch: each listing costs a request of a tight limit. */
export const needVisibility = <T extends { visible: boolean }>(listings: readonly T[], visible: boolean): T[] =>
  listings.filter(l => l.visible !== visible);

/** The unit price the backend compares; `unit_platinum` in wfm.rs must agree. */
export const unitPrice = (order: { platinum: number; perTrade?: number | null }) =>
  Math.max(1, Math.round(order.platinum / bundleSize(order)));

/** Whether the audit still describes the order: it is listed at the price that was compared. */
export const isCurrentAudit = (
  item: OrderAuditItem, order: { platinum: number; perTrade?: number | null; visible: boolean },
) => order.visible && unitPrice(order) === item.myPrice;

/** The audit after the order was moved to `price`, a target from `targetPriceForMode`. */
export const afterReprice = (item: OrderAuditItem, price: number): OrderAuditItem =>
  ({ ...item, myPrice: price, status: "best", suggestedPrice: null, delta: 0 });

export function summarizeAudit(items: readonly OrderAuditItem[]): {
  undercut: number; underpriced: number; best: number; noCompetition: number; actionable: number;
} {
  const counts: Record<AuditStatus, number> = { undercut: 0, underpriced: 0, best: 0, noCompetition: 0 };
  for (const item of items) counts[item.status]++;
  return { ...counts, actionable: counts.undercut + counts.underpriced };
}

/** Badge text and colour. "underpriced" on a buy order means paying too much, so its label depends on the side. */
export function auditStatusMeta(
  status: AuditStatus, orderType: OrderAuditItem["orderType"] = "sell",
): { label: string; tone: string; hint: string } {
  const buy = orderType === "buy";
  switch (status) {
    case "undercut":
      return {
        label: buy ? "Outbid" : "Undercut", tone: "text-danger",
        hint: buy ? "Another buyer is offering more than you." : "Another seller is cheaper than you.",
      };
    case "underpriced":
      return buy
        ? { label: "Overpaying", tone: "text-warning", hint: "You are paying more than needed to beat the next buyer; you can lower the price." }
        : { label: "Underpriced", tone: "text-warning", hint: "You are cheaper than needed to beat the next seller; you can raise the price." };
    case "best":
      return { label: "Best price", tone: "text-success", hint: "Your order is ahead of the competition; no change needed." };
    case "noCompetition":
      return { label: "No competition", tone: "text-info", hint: "No other order found to compare with." };
  }
}
