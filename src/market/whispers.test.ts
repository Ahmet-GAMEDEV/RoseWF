import assert from "node:assert/strict";
import { test } from "node:test";
import { appendWhisper, isUnread, MAX_WHISPERS } from "./whispers.ts";

test("a message is unread unless the open message list is on screen", () => {
  const view = { loggedIn: true, visible: true, tab: "messages" } as const;
  assert.equal(isUnread(view), false);
  assert.equal(isUnread({ ...view, tab: "listings" }), true);
  // The message tab was left open, but another page or the game is in front.
  assert.equal(isUnread({ ...view, visible: false }), true);
  assert.equal(isUnread({ ...view, loggedIn: false, visible: false }), false);
});

test("whispers keep their order and only the newest up to the limit", () => {
  assert.deepEqual(appendWhisper([1, 2], 3), [1, 2, 3]);
  let list: number[] = [];
  for (let i = 0; i < MAX_WHISPERS + 50; i++) list = appendWhisper(list, i);
  assert.equal(list.length, MAX_WHISPERS);
  assert.equal(list[0], 50);
  assert.equal(list.at(-1), MAX_WHISPERS + 49);
});
