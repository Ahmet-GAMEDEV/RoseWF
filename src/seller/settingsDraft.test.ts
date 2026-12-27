import assert from "node:assert/strict";
import { test } from "node:test";
import { createConfigTracker, mergeDraft } from "./settingsDraft.ts";
import type { SellerConfig } from "./types";

const config = (over: Partial<SellerConfig> = {}) =>
  ({ minPrice: 10, soundAlerts: true, locked: [], ...over }) as unknown as SellerConfig;

test("a second change before the backend answered keeps the first", () => {
  const tracker = createConfigTracker(config());
  tracker.apply(c => ({ ...c, minPrice: 25 }));
  // A poll that was already under way still brings the old settings.
  tracker.observe(config());
  const sent = tracker.apply(c => ({ ...c, soundAlerts: false }));
  assert.equal(sent.minPrice, 25);
  assert.equal(sent.soundAlerts, false);
});

test("settings changed by the backend are taken over", () => {
  const tracker = createConfigTracker(config());
  tracker.apply(c => ({ ...c, minPrice: 5000 }));
  tracker.observe(config({ minPrice: 1000, blockedBuyers: ["Spammer"] }));
  const sent = tracker.apply(c => ({ ...c, soundAlerts: false }));
  assert.equal(sent.minPrice, 1000);
  assert.deepEqual(sent.blockedBuyers, ["Spammer"]);
});

test("a refused change is not sent again with the next one", () => {
  const tracker = createConfigTracker(config());
  tracker.apply(c => ({ ...c, minPrice: -1 }));
  tracker.reject();
  assert.equal(tracker.apply(c => ({ ...c, soundAlerts: false })).minPrice, 10);
});

test("a saved number does not wipe the one being typed", () => {
  const before = { a: "1", b: "2" };
  assert.deepEqual(mergeDraft({ a: "7", b: "35" }, before, { a: "7", b: "2" }), { a: "7", b: "35" });
  // Clamped by the backend: that value wins.
  assert.deepEqual(mergeDraft({ a: "700", b: "2" }, before, { a: "100", b: "2" }), { a: "100", b: "2" });
  const draft = { a: "x", b: "y" };
  assert.equal(mergeDraft(draft, before, { ...before }), draft);
});
