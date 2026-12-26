import assert from "node:assert/strict";
import { test } from "node:test";
import { filterAndSort, fold, PLAIN_VIEW, type Columns, type View } from "./tableLogic.ts";

type Row = { name: string; kind: string; price: number | null };
const rows: Row[] = [
  { name: "İvara Prime", kind: "set", price: 90 },
  { name: "Işık", kind: "mod", price: null },
  { name: "Çelik", kind: "mod", price: 5 },
  { name: "Dart", kind: "mod", price: 20 },
];
const columns: Columns<Row> = { name: r => r.name, price: r => r.price };
const names = (view: Partial<View>) =>
  filterAndSort(rows, { ...PLAIN_VIEW, ...view }, r => [r.name], columns, r => r.kind).map(r => r.name);

test("fold treats İ, ı, I and i as the same letter", () => {
  assert.deepEqual(["İ", "ı", "I", "i"].map(fold), ["i", "i", "i", "i"]);
});

test("search matches across the dotted and dotless i", () => {
  for (const query of ["ivara", "IVARA", "İvara", " ıvara "]) assert.deepEqual(names({ query }), ["İvara Prime"]);
  assert.deepEqual(names({ query: "isik" }), []); // ş is not s
  assert.deepEqual(names({ query: "IŞIK" }), ["Işık"]);
});

test("without a sort the backend's order stays; kind narrows it", () => {
  assert.deepEqual(names({}), rows.map(r => r.name));
  assert.deepEqual(names({ kind: "set" }), ["İvara Prime"]);
});

test("names sort by the Turkish alphabet: ç before d, ı before i", () => {
  assert.deepEqual(names({ sort: { column: "name", descending: false } }), ["Çelik", "Dart", "Işık", "İvara Prime"]);
});

test("missing values go last in both directions and the input is not reordered", () => {
  const before = rows.map(r => r.name);
  assert.deepEqual(names({ sort: { column: "price", descending: false } }), ["Çelik", "Dart", "İvara Prime", "Işık"]);
  assert.deepEqual(names({ sort: { column: "price", descending: true } }), ["İvara Prime", "Dart", "Çelik", "Işık"]);
  assert.deepEqual(rows.map(r => r.name), before);
});
