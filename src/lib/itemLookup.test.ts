import assert from "node:assert/strict";
import { test } from "node:test";
import { findItemByName, searchItems } from "./itemLookup.ts";

const items = ["Ignis Wraith", "Primed Flow", "Prisma Grinlok"].map((item_name, i) =>
  ({ id: String(i), item_name, url_name: item_name.toLowerCase().replace(/ /g, "_") }));

test("an item is found by its whole name in any case", () => {
  assert.equal(findItemByName(items, "PRIMED flow")?.url_name, "primed_flow");
  assert.equal(findItemByName(items, "Primed"), undefined);
  assert.equal(findItemByName([], "Primed Flow"), undefined);
});

test("the search accepts every Turkish i", () => {
  for (const query of ["ignis", "IGNIS", "İGNİS", " ıgnıs "]) {
    assert.deepEqual(searchItems(items, query, 8).map(i => i.item_name), ["Ignis Wraith"], query);
  }
});

test("the search needs two letters and stops at the limit", () => {
  assert.deepEqual(searchItems(items, " p ", 8), []);
  assert.equal(searchItems(items, "pri", 8).length, 2);
  assert.equal(searchItems(items, "pri", 1).length, 1);
});
