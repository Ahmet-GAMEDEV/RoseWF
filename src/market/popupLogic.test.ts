import assert from "node:assert/strict";
import { test } from "node:test";
import { orderWhisper, pickSubtype, statsFor, unitPrice } from "./popupLogic.ts";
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

test("whisper names the order's rank or subtype", () => {
  const text = (name: string) => `/w Tenno Hi! I want to buy: "${name}" for 12 platinum. (warframe.market)`;
  assert.equal(orderWhisper(order(), "sell", "Ash Prime Set"), text("Ash Prime Set"));
  assert.equal(orderWhisper(order({ rank: 0 }), "sell", "Primed Flow"), text("Primed Flow (rank 0)"));
  assert.equal(orderWhisper(order({ subtype: "radiant" }), "sell", "Meso K9 Relic"), text("Meso K9 Relic (radiant)"));
  assert.match(orderWhisper(order(), "buy", "X"), /want to sell:/);
});
