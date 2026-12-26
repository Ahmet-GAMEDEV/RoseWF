// Everything the opportunities screen and its tab badge read out of a plan.
import { lineValue } from "./format.ts";
import type { Plan, SellLine } from "./types";

export type BuyerLine = SellLine & { buyer: NonNullable<SellLine["buyer"]> };

const TOP_VALUABLE = 8;

export const planLines = (plan: Plan | null): SellLine[] => (plan ? [...plan.sell, ...plan.waiting] : []);

export function opportunities(plan: Plan | null) {
  const lines = planLines(plan);
  const buyers = lines.filter((l): l is BuyerLine => l.buyer != null).sort((a, b) => b.buyer.price - a.buyer.price);
  const rising = lines.filter(l => l.trend === "rising").sort((a, b) => b.trendPct - a.trendPct);
  const falling = lines.filter(l => l.trend === "falling").sort((a, b) => a.trendPct - b.trendPct);
  const valuable = [...lines].sort((a, b) => lineValue(b) - lineValue(a)).slice(0, TOP_VALUABLE);
  return {
    buyers,
    rising,
    falling,
    valuable,
    /** One copy to each waiting buyer. */
    cash: buyers.reduce((sum, l) => sum + l.buyer.price, 0),
  };
}

/** Lines with a buyer right now or a rising price (one line counts once), and sets worth completing. */
export const opportunityCount = (plan: Plan | null) =>
  planLines(plan).filter(l => l.buyer != null || l.trend === "rising").length + (plan?.nearSets?.length ?? 0);
