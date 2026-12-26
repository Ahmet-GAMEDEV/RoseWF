import assert from "node:assert/strict";
import { test } from "node:test";
import { buildFifoLedger, computePortfolioLiquidity, computeSessionStats, parseSingleTradeItem } from "./fifoLedger.ts";
import type { Plan, Sale, SellLine } from "./types.ts";

const START = Date.UTC(2026, 0, 1);
/** A trade `hour` hours in; negative platinum is a purchase. */
const trade = (hour: number, platinum: number, ...items: string[]): Sale =>
  ({ at: new Date(START + hour * 3_600_000).toISOString(), player: "p", items, platinum });
const near = (actual: number, expected: number) =>
  assert.ok(Math.abs(actual - expected) < 1e-6, `${actual} is not ${expected}`);

const line = (over: Partial<SellLine>): SellLine => ({
  key: "k", slug: "k", name: "k", kind: "other", rank: null, subtype: null, quantity: 1, price: 10, value: 10,
  weekly: 1, trendPct: 0, trend: "stable", marginNote: null, reason: "", buyer: null, ...over,
});
const plan = (sell: SellLine[], waiting: SellLine[] = []): Plan =>
  ({ createdAt: "", inventoryAt: "", sell, waiting, ducats: [], kept: [], unknown: [], notes: [], nearSets: [], buy: [] });

test("a single item is read with or without a count", () => {
  assert.deepEqual(parseSingleTradeItem([" Forma Blueprint "]), { name: "Forma Blueprint", key: "forma blueprint", qty: 1 });
  for (const text of ["Lith G1 Relic ×12", "Lith G1 Relic x 12", "Lith G1 Relic x12", "Lith G1 Relic × 12"]) {
    assert.deepEqual(parseSingleTradeItem([text]), { name: "Lith G1 Relic", key: "lith g1 relic", qty: 12 }, text);
  }
  assert.deepEqual(parseSingleTradeItem(["Item ×0"]), { name: "Item", key: "item", qty: 1 });
  // Not a count: the x belongs to the name.
  assert.equal(parseSingleTradeItem(["Vex3"])?.name, "Vex3");
});

test("no items, a blank one and a bundle are no single item", () => {
  for (const items of [[], [" "], ["A", "B"]]) assert.equal(parseSingleTradeItem(items), null);
});

test("no trades make an empty ledger without NaN", () => {
  assert.deepEqual(buildFifoLedger([]), {
    flips: [], openLots: [], realizedProfit: 0, totalCost: 0, totalRevenue: 0, avgRoiPct: 0,
    winCount: 0, lossCount: 0, winRatePct: 0, avgHoldHours: 0, openCostTotal: 0, skippedBundles: 0,
  });
});

test("a purchase and its sale make one flip, whatever the order and case they come in", () => {
  const sales = [trade(10, 60, "ash prime set"), trade(0, -40, "Ash Prime Set")];
  const before = structuredClone(sales);
  const ledger = buildFifoLedger(sales);
  assert.deepEqual(ledger.flips, [{
    item: "ash prime set", qty: 1, buyTotal: 40, sellTotal: 60, netProfit: 20, roiPct: 50, holdHours: 10,
    boughtAt: sales[1].at, soldAt: sales[0].at,
  }]);
  assert.deepEqual(ledger.openLots, []);
  assert.equal(ledger.realizedProfit, 20);
  assert.equal(ledger.avgRoiPct, 50);
  assert.equal(ledger.winRatePct, 100);
  assert.deepEqual(sales, before);
});

test("three copies sold one by one are three flips, newest first, and cost what was paid", () => {
  const ledger = buildFifoLedger([trade(0, -10, "Relic ×3"), trade(1, 5, "Relic"), trade(2, 6, "Relic"), trade(3, 7, "Relic")]);
  assert.deepEqual(ledger.flips.map(f => [f.qty, f.sellTotal, f.holdHours]), [[1, 7, 3], [1, 6, 2], [1, 5, 1]]);
  near(ledger.totalCost, 10);
  near(ledger.realizedProfit, 8);
  assert.equal(ledger.avgHoldHours, 2);
  assert.equal(ledger.openLots.length, 0);
});

test("a partly sold lot stays open with what is left", () => {
  const ledger = buildFifoLedger([trade(0, -30, "Relic ×3"), trade(1, 15, "Relic")]);
  assert.deepEqual(ledger.openLots, [{ item: "Relic", qty: 2, unitCost: 10, totalCost: 20, boughtAt: trade(0, 0).at }]);
  assert.equal(ledger.openCostTotal, 20);
  assert.equal(ledger.realizedProfit, 5);
});

test("the oldest lot is used up first, across lots of different prices", () => {
  const ledger = buildFifoLedger([
    trade(5, 80, "Relic ×4"), trade(2, -90, "Relic ×3"), trade(0, -20, "Relic ×2"), trade(1, -7, "Other"),
  ]);
  assert.deepEqual(
    ledger.flips.map(f => [f.qty, f.buyTotal, f.sellTotal, f.netProfit, f.holdHours]),
    [[2, 60, 40, -20, 3], [2, 20, 40, 20, 5]],
  );
  assert.deepEqual(ledger.openLots.map(l => [l.item, l.qty, l.totalCost]), [["Other", 1, 7], ["Relic", 1, 30]]);
  assert.equal(ledger.openCostTotal, 37);
  assert.equal(ledger.avgHoldHours, 4);
});

test("a loss counts against ROI and win rate; breaking even is neither", () => {
  const ledger = buildFifoLedger([
    trade(0, -100, "A"), trade(1, 50, "A"),
    trade(2, -10, "B"), trade(3, 20, "B"),
    trade(4, -10, "C ×3"), trade(5, 10, "C ×3"),
    trade(6, -10, "D"), trade(7, 15, "D"),
  ]);
  assert.equal(ledger.flips.at(-1)?.roiPct, -50);
  assert.deepEqual([ledger.winCount, ledger.lossCount, ledger.winRatePct], [2, 1, 50]);
  assert.equal(ledger.realizedProfit, -35);
  assert.deepEqual([ledger.totalCost, ledger.totalRevenue], [130, 95]);
  near(ledger.avgRoiPct, (-35 / 130) * 100);
});

test("copies that were never bought are no flip, nor is a purchase after the sale", () => {
  const ledger = buildFifoLedger([trade(0, 50, "Farmed"), trade(1, -10, "Farmed"), trade(2, 60, "Farmed ×3")]);
  assert.deepEqual(ledger.flips.map(f => [f.qty, f.buyTotal, f.sellTotal]), [[1, 10, 20]]);
  assert.equal(ledger.totalRevenue, 20);
});

test("bundles are counted and skipped; swaps without platinum are ignored", () => {
  const ledger = buildFifoLedger([trade(0, -50, "A", "B"), trade(1, 40, "A"), trade(2, 90, "A", "B"), trade(3, 0, "A", "B")]);
  assert.equal(ledger.skippedBundles, 2);
  assert.deepEqual([ledger.flips, ledger.openLots], [[], []]);
});

test("the session counts its own trades and gives a rate from five minutes on", () => {
  const at = (minutes: number) => START + minutes * 60_000;
  const sales = [trade(-1, 500, "Old"), trade(0, 40, "A"), trade(0.05, -10, "B")];
  assert.deepEqual(computeSessionStats(sales, START, at(4.9)).platPerHour, null);
  assert.deepEqual(computeSessionStats(sales, START, at(5)), { netPlat: 30, tradeCount: 2, elapsedMinutes: 5, platPerHour: 360 });
  assert.equal(computeSessionStats(sales, START, at(90)).platPerHour, 20);
  assert.equal(computeSessionStats([sales[0]], START, at(90)).platPerHour, null);
  assert.equal(computeSessionStats([], START, START - 1000).elapsedMinutes, 0);
});

test("the liquidity tiers split at 35 and 10 a week and add up to the total", () => {
  const buyer = { user: "u", price: 9 };
  const l = computePortfolioLiquidity(plan(
    [line({ weekly: 35, price: 7, quantity: 3 }), line({ weekly: 34.9, price: 11, buyer })],
    [line({ weekly: 10, price: 13 }), line({ weekly: 9.9, price: 17, quantity: 2, buyer })],
  ));
  assert.deepEqual([l.fastPlat, l.mediumPlat, l.slowPlat, l.totalPlat], [21, 24, 34, 79]);
  assert.deepEqual([l.fastCount, l.mediumCount, l.slowCount], [1, 2, 1]);
  assert.equal(l.instantBuyerPlat, 18);
  assert.equal(l.fastPlat + l.mediumPlat + l.slowPlat, l.totalPlat);
  for (const pct of [l.fastPct, l.mediumPct, l.slowPct]) assert.ok(pct >= 0 && pct <= 100);
  near(l.fastPct + l.mediumPct + l.slowPct, 100);
});

test("no plan and an empty plan have zero liquidity", () => {
  for (const p of [null, plan([])]) {
    assert.ok(Object.values(computePortfolioLiquidity(p)).every(v => v === 0));
  }
});
