import assert from "node:assert/strict";
import { test } from "node:test";
import { bestIngame, chartPoints, isListable, orderWhisper, pickSubtype, recentMedian, statsFor, unitPrice } from "./popupLogic.ts";
import type { WfmPublicOrder } from "../types/market.ts";

const order = (over: Partial<WfmPublicOrder> = {}): WfmPublicOrder => ({
  platinum: 12, quantity: 1, user: { ingameName: "Tenno", reputation: 0, status: "ingame" }, ...over,
});

test("subtype selection prefers the wanted one, else the first", () => {
  const relic = ["intact", "radiant"];
  assert.equal(pickSubtype(relic, "radiant"), "radiant");
  assert.equal(pickSubtype(relic, "unknown"), "intact");
  assert.equal(pickSubtype(relic), "intact");
  assert.equal(pickSubtype([], "radiant"), null);
});

test("a bundle price becomes a whole unit price of at least 1", () => {
  assert.equal(unitPrice(order()), 12);
  assert.equal(unitPrice(order({ perTrade: 6 })), 2);
  assert.equal(unitPrice(order({ platinum: 1, perTrade: 6 })), 1);
});

test("statistics keep the shown subtype only", () => {
  const point = (subtype?: string) => ({ datetime: "d", median: 1, volume: 1, subtype });
  const stats = [point("intact"), point("radiant"), point()];
  assert.deepEqual(statsFor(stats, "radiant"), [stats[1], stats[2]]);
  assert.deepEqual(statsFor(stats, null), stats);
});

test("the live price is that of a player in the game, per unit", () => {
  const online = order({ platinum: 5, user: { ingameName: "A", reputation: 0, status: "online" } });
  assert.equal(bestIngame([order({ platinum: 30, perTrade: 6 }), order(), online]), 5);
  assert.equal(bestIngame([online]), null);
  assert.equal(bestIngame(undefined), null);
});

const stat = (day: string, median: number, volume: number, mod_rank?: number) =>
  ({ datetime: `2026-12-${day}T00:00:00.000+00:00`, median, volume, mod_rank });

test("a chart covers calendar days, oldest first, and skips days without sales", () => {
  const stats = [stat("20", 12, 1), stat("01", 10, 1), stat("07", 11, 1), stat("06", 9, 1), stat("19", 0, 0)];
  const days = (n: number) => chartPoints(stats, n, null).points.map(p => p.date.slice(8));
  assert.deepEqual(days(90), ["01", "06", "07", "20"]);
  // The 7th is the first of the fourteen days up to the 20th.
  assert.deepEqual(days(14), ["07", "20"]);
  assert.deepEqual(chartPoints([], 14, null), { points: [], rank: null });
});

test("a chart never mixes ranks, and merges what else shares a day", () => {
  const ranked = [stat("01", 10, 5, 0), stat("01", 90, 1, 5), stat("02", 11, 5, 0), stat("02", 95, 1, 5)];
  const chart = (rank: number | null) => {
    const { points, rank: shown } = chartPoints(ranked, 30, rank);
    return [shown, ...points.map(p => p.price)];
  };
  assert.deepEqual(chart(0), [0, 10, 11]);
  assert.deepEqual(chart(5), [5, 90, 95]);
  assert.deepEqual(chart(4), [5, 90, 95]);
  assert.deepEqual(chart(null), [0, 10, 11]);
  assert.deepEqual(chartPoints([stat("01", 10, 1), stat("01", 20, 3)], 30, null).points,
    [{ date: "2026-12-01", price: 17.5, volume: 4 }]);
});

test("the recent median is that of the chosen rank alone", () => {
  const ranked = [stat("01", 1, 9, 0), stat("02", 10, 3, 0), stat("02", 90, 1, 5), stat("03", 20, 1, 0), stat("03", 100, 1, 5)];
  assert.equal(recentMedian(ranked, 0), 12.5);
  assert.equal(recentMedian(ranked, 5), 95);
  // A rank between the two has no statistics of its own.
  assert.equal(recentMedian(ranked, 3), null);
  assert.equal(recentMedian([stat("02", 10, 1), stat("03", 20, 1)], 0), 15);
  assert.equal(recentMedian([], 0), null);
});

test("only whole prices and quantities from 1 up can be listed", () => {
  assert.equal(isListable(1, 1), true);
  for (const [price, qty] of [[0, 1], [-5, 1], [10, 0], [10, 1.5], [2.5, 1], [NaN, 1]]) {
    assert.equal(isListable(price, qty), false, `${price} ×${qty}`);
  }
});

test("whisper names the order's rank or subtype", () => {
  const text = (name: string) => `/w Tenno Hi! I want to buy: "${name}" for 12 platinum. (warframe.market)`;
  assert.equal(orderWhisper(order(), "sell", "Ash Prime Set"), text("Ash Prime Set"));
  assert.equal(orderWhisper(order({ rank: 0 }), "sell", "Primed Flow"), text("Primed Flow (rank 0)"));
  assert.equal(orderWhisper(order({ subtype: "radiant" }), "sell", "Meso K9 Relic"), text("Meso K9 Relic (radiant)"));
  assert.match(orderWhisper(order(), "buy", "X"), /want to sell:/);
});
