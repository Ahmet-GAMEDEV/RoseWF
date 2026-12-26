import assert from "node:assert/strict";
import { test } from "node:test";
import { keepSame } from "./keepSame.ts";

test("equal data keeps the previous object, changed data replaces it", () => {
  const before = { weekPlat: 10, topItems: [{ name: "a", count: 1 }] };
  assert.equal(keepSame(before, structuredClone(before)), before);
  const after = { weekPlat: 10, topItems: [{ name: "a", count: 2 }] };
  assert.equal(keepSame(before, after), after);
  assert.equal(keepSame(undefined, after), after);
});
