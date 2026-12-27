import assert from "node:assert/strict";
import { test } from "node:test";
import { filterAndSort, fold, PLAIN_VIEW, type Columns, type View } from "./tableLogic.ts";

type Row = { name: string; kind: string; price: number | null };
const rows: Row[] = [
  { name: "Ivara Prime", kind: "set", price: 90 },
  { name: "Serration", kind: "mod", price: null },
  { name: "Condition Overload", kind: "mod", price: 5 },
  { name: "dart", kind: "mod", price: 20 },
];
const columns: Columns<Row> = { name: r => r.name, price: r => r.price };
const names = (view: Partial<View>) =>
  filterAndSort(rows, { ...PLAIN_VIEW, ...view }, r => [r.name], columns, r => r.kind).map(r => r.name);

test("fold treats dotted, dotless and plain i as the same letter", () => {
  assert.deepEqual(["\u0130", "\u0131", "I", "i"].map(fold), ["i", "i", "i", "i"]);
});

test("search matches across the dotted and dotless i", () => {
  for (const query of ["ivara", "IVARA", "\u0130vara", " \u0131vara "]) assert.deepEqual(names({ query }), ["Ivara Prime"]);
  assert.deepEqual(names({ query: "ivora" }), []);
  assert.deepEqual(names({ query: "SERRAT" }), ["Serration"]);
});

test("without a sort the backend's order stays; kind narrows it", () => {
  assert.deepEqual(names({}), rows.map(r => r.name));
  assert.deepEqual(names({ kind: "set" }), ["Ivara Prime"]);
});

test("names sort alphabetically, whatever their case", () => {
  assert.deepEqual(names({ sort: { column: "name", descending: false } }), ["Condition Overload", "dart", "Ivara Prime", "Serration"]);
});

test("missing values go last in both directions and the input is not reordered", () => {
  const before = rows.map(r => r.name);
  assert.deepEqual(names({ sort: { column: "price", descending: false } }), ["Condition Overload", "dart", "Ivara Prime", "Serration"]);
  assert.deepEqual(names({ sort: { column: "price", descending: true } }), ["Ivara Prime", "dart", "Condition Overload", "Serration"]);
  assert.deepEqual(rows.map(r => r.name), before);
});
