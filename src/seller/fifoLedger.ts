// What the trade history and the plan say about profit: no JSX, so `node --test` can load it.
import { lineValue } from "./format.ts";
import { planLines } from "./insights.ts";
import type { Plan, Sale } from "./types";

/** Copies bought in one trade and sold in another. */
export interface MatchedFlip {
  item: string;
  qty: number;
  buyTotal: number;
  sellTotal: number;
  netProfit: number;
  roiPct: number;
  holdHours: number;
  boughtAt: string;
  soldAt: string;
}

/** Copies bought and not sold yet. */
export interface OpenLot { item: string; qty: number; unitCost: number; totalCost: number; boughtAt: string }

export interface FifoLedger {
  /** Newest sale first. */
  flips: MatchedFlip[];
  /** Oldest purchase first, the order they will be used up in. */
  openLots: OpenLot[];
  realizedProfit: number;
  /** Cost and revenue of the matched copies only. */
  totalCost: number;
  totalRevenue: number;
  /** Profit over cost of all flips together, so a 1p flip does not outweigh a 100p one. */
  avgRoiPct: number;
  winCount: number;
  lossCount: number;
  /** Share of all flips; one that broke even is neither a win nor a loss. */
  winRatePct: number;
  /** Per copy, so it does not depend on how a sale was split over lots. */
  avgHoldHours: number;
  openCostTotal: number;
  /** Platinum trades left out because they were not about exactly one kind of item. */
  skippedBundles: number;
}

export interface SessionStats {
  netPlat: number;
  tradeCount: number;
  elapsedMinutes: number;
  /** Null while there is too little to tell. */
  platPerHour: number | null;
}

export interface PortfolioLiquidity {
  fastPlat: number;
  fastCount: number;
  fastPct: number;
  mediumPlat: number;
  mediumCount: number;
  mediumPct: number;
  slowPlat: number;
  slowCount: number;
  slowPct: number;
  /** One copy to each waiting buyer, at the buyer's price. */
  instantBuyerPlat: number;
  totalPlat: number;
}

const HOUR_MS = 3_600_000;
const SESSION_MIN_MINUTES = 5;
const FAST_WEEKLY = 35;
const MEDIUM_WEEKLY = 10;

/** Drops float noise: three copies for 10p must cost 10p again when sold one by one. */
const tidy = (n: number) => Math.round(n * 1e6) / 1e6;
const percent = (part: number, whole: number) => (whole > 0 ? (part / whole) * 100 : 0);

/** Reads `Item ×N`, `Item x N` or `Item`. Null for a bundle: its price cannot be split honestly. */
export function parseSingleTradeItem(items: string[]): { name: string; key: string; qty: number } | null {
  if (items.length !== 1) return null;
  const text = items[0].trim();
  // A letter x only counts after a space, or it could be the end of a name.
  const counted = /^(.*\S)(?:\s*×|\s+x)\s*(\d+)$/i.exec(text);
  const name = counted ? counted[1] : text;
  if (!name) return null;
  return { name, key: name.toLowerCase(), qty: counted ? Math.max(1, Number(counted[2])) : 1 };
}

/**
 * Matches each sale with the oldest copies bought of the same item. Copies sold
 * without a purchase on record were farmed, so they are no flip and are left out.
 */
export function buildFifoLedger(sales: Sale[]): FifoLedger {
  // The history comes newest first; reversed, trades of the same instant stay in order too.
  const trades = sales.map(sale => ({ sale, time: Date.parse(sale.at) })).reverse().sort((a, b) => a.time - b.time);

  interface Lot { item: string; qty: number; unitCost: number; at: string; time: number }
  const lots: Lot[] = [];
  const queues = new Map<string, Lot[]>();
  const flips: MatchedFlip[] = [];
  let skippedBundles = 0;
  let copies = 0;
  let copyHours = 0;

  for (const { sale, time } of trades) {
    if (sale.platinum === 0) continue; // Item for item: there is no price to book.
    const traded = parseSingleTradeItem(sale.items);
    if (!traded) {
      skippedBundles += 1;
      continue;
    }
    const unitPrice = Math.abs(sale.platinum) / traded.qty;
    const queue = queues.get(traded.key) ?? [];
    if (sale.platinum < 0) {
      const lot = { item: traded.name, qty: traded.qty, unitCost: unitPrice, at: sale.at, time };
      lots.push(lot);
      queue.push(lot);
      queues.set(traded.key, queue);
      continue;
    }
    let left = traded.qty;
    while (left > 0 && queue.length > 0) {
      const lot = queue[0];
      const qty = Math.min(left, lot.qty);
      const buyTotal = tidy(lot.unitCost * qty);
      const sellTotal = tidy(unitPrice * qty);
      const netProfit = tidy(sellTotal - buyTotal);
      const holdHours = (time - lot.time) / HOUR_MS;
      flips.push({
        item: traded.name, qty, buyTotal, sellTotal, netProfit, roiPct: percent(netProfit, buyTotal),
        holdHours, boughtAt: lot.at, soldAt: sale.at,
      });
      copies += qty;
      copyHours += holdHours * qty;
      left -= qty;
      lot.qty -= qty;
      if (lot.qty === 0) queue.shift();
    }
  }

  const sum = <T>(rows: T[], value: (row: T) => number) => tidy(rows.reduce((total, row) => total + value(row), 0));
  const openLots = lots.filter(l => l.qty > 0).map(l => ({
    item: l.item, qty: l.qty, unitCost: l.unitCost, totalCost: tidy(l.unitCost * l.qty), boughtAt: l.at,
  }));
  const realizedProfit = sum(flips, f => f.netProfit);
  const totalCost = sum(flips, f => f.buyTotal);
  const winCount = flips.filter(f => f.netProfit > 0).length;
  return {
    flips: flips.reverse(),
    openLots,
    realizedProfit,
    totalCost,
    totalRevenue: sum(flips, f => f.sellTotal),
    avgRoiPct: percent(realizedProfit, totalCost),
    winCount,
    lossCount: flips.filter(f => f.netProfit < 0).length,
    winRatePct: percent(winCount, flips.length),
    avgHoldHours: copies ? copyHours / copies : 0,
    openCostTotal: sum(openLots, l => l.totalCost),
    skippedBundles,
  };
}

export function computeSessionStats(sales: Sale[], sessionStartMs: number, nowMs: number): SessionStats {
  const trades = sales.filter(s => Date.parse(s.at) >= sessionStartMs);
  const netPlat = trades.reduce((total, s) => total + s.platinum, 0);
  const elapsedMinutes = Math.max(0, (nowMs - sessionStartMs) / 60_000);
  const telling = elapsedMinutes >= SESSION_MIN_MINUTES && trades.length > 0;
  return { netPlat, tradeCount: trades.length, elapsedMinutes, platPerHour: telling ? netPlat / (elapsedMinutes / 60) : null };
}

/** Splits the plan by how many copies the market moves in a week. */
export function computePortfolioLiquidity(plan: Plan | null): PortfolioLiquidity {
  const fast = { plat: 0, count: 0 };
  const medium = { plat: 0, count: 0 };
  const slow = { plat: 0, count: 0 };
  let instantBuyerPlat = 0;
  for (const line of planLines(plan)) {
    const tier = line.weekly >= FAST_WEEKLY ? fast : line.weekly >= MEDIUM_WEEKLY ? medium : slow;
    tier.plat += lineValue(line);
    tier.count += 1;
    instantBuyerPlat += line.buyer?.price ?? 0;
  }
  const totalPlat = fast.plat + medium.plat + slow.plat;
  return {
    fastPlat: fast.plat, fastCount: fast.count, fastPct: percent(fast.plat, totalPlat),
    mediumPlat: medium.plat, mediumCount: medium.count, mediumPct: percent(medium.plat, totalPlat),
    slowPlat: slow.plat, slowCount: slow.count, slowPct: percent(slow.plat, totalPlat),
    instantBuyerPlat, totalPlat,
  };
}
