import assert from "node:assert/strict";
import { test } from "node:test";
import { opportunities, opportunityCount, planLines } from "./insights.ts";
import type { Plan, SellLine } from "./types.ts";

const line = (key: string, over: Partial<SellLine> = {}): SellLine => ({
  key, slug: key, name: key, kind: "other", rank: null, subtype: null, quantity: 1, price: 10, value: 10,
  weekly: 1, trendPct: 0, trend: "stable", marginNote: null, reason: "", buyer: null, ...over,
});
const plan = (sell: SellLine[] = [], waiting: SellLine[] = []): Plan =>
  ({ createdAt: "", inventoryAt: "", sell, waiting, ducats: [], kept: [], unknown: [], notes: [], nearSets: [], buy: [] });
const keys = (lines: SellLine[]) => lines.map(l => l.key);
const nothing = { buyers: [], rising: [], falling: [], valuable: [], cash: 0 };

test("no plan and an empty plan have no opportunities", () => {
  for (const p of [null, plan()]) {
    assert.deepEqual(planLines(p), []);
    assert.deepEqual(opportunities(p), nothing);
    assert.equal(opportunityCount(p), 0);
  }
});

test("buyers come from both lists, best offer first, one copy each in cash", () => {
  const found = opportunities(plan(
    [line("low", { buyer: { user: "a", price: 5 }, quantity: 4 }), line("none")],
    [line("high", { buyer: { user: "b", price: 40 } })],
  ));
  assert.deepEqual(keys(found.buyers), ["high", "low"]);
  assert.equal(found.cash, 45);
});

test("rising and falling put the strongest move first", () => {
  const found = opportunities(plan([
    line("up5", { trend: "rising", trendPct: 5 }),
    line("down8", { trend: "falling", trendPct: -8 }),
    line("up30", { trend: "rising", trendPct: 30 }),
    line("down25", { trend: "falling", trendPct: -25 }),
    line("flat"),
  ]));
  assert.deepEqual(keys(found.rising), ["up30", "up5"]);
  assert.deepEqual(keys(found.falling), ["down25", "down8"]);
});

test("valuable is the top 8 by price times quantity and leaves the plan unsorted", () => {
  const lines = Array.from({ length: 10 }, (_, i) => line(`l${i}`, { price: i + 1 }));
  lines.push(line("stack", { price: 3, quantity: 100 }));
  const input = plan(lines);
  const before = keys(input.sell);
  assert.deepEqual(keys(opportunities(input).valuable), ["stack", "l9", "l8", "l7", "l6", "l5", "l4", "l3"]);
  assert.deepEqual(keys(input.sell), before);
});

test("each set worth completing counts as an opportunity", () => {
  const near = {
    setSlug: "s", setName: "S", missingSlug: "m", missingName: "M", missingQty: 1, ownedParts: 3, totalParts: 4,
    setValue: 80, missingCost: 20, ownedValue: 30, netProfit: 30, built: false,
  };
  assert.equal(opportunityCount({ ...plan([line("up", { trend: "rising" })]), nearSets: [near, near] }), 3);
});

test("a line with a buyer and a rising price counts once", () => {
  const buyer = { user: "a", price: 1 };
  assert.equal(opportunityCount(plan(
    [line("both", { buyer, trend: "rising" }), line("buyer", { buyer })],
    [line("rising", { trend: "rising" }), line("falling", { trend: "falling" })],
  )), 3);
});
