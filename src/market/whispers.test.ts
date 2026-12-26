import assert from "node:assert/strict";
import { test } from "node:test";
import { appendWhisper, MAX_WHISPERS } from "./whispers.ts";

test("whispers keep their order and only the newest up to the limit", () => {
  assert.deepEqual(appendWhisper([1, 2], 3), [1, 2, 3]);
  let list: number[] = [];
  for (let i = 0; i < MAX_WHISPERS + 50; i++) list = appendWhisper(list, i);
  assert.equal(list.length, MAX_WHISPERS);
  assert.equal(list[0], 50);
  assert.equal(list.at(-1), MAX_WHISPERS + 49);
});
