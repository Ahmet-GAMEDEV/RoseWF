import assert from "node:assert/strict";
import { test } from "node:test";
import { agoLabel, parsePrice, suggestedTargetPrice, watchGap } from "./watchlistLogic.ts";

test("a buy target starts 10% under the cheapest seller, never below 1", () => {
  assert.equal(suggestedTargetPrice("buy", 50, 10), 45);
  assert.equal(suggestedTargetPrice("buy", 15), 13);
  assert.equal(suggestedTargetPrice("buy", 1), 1);
});

test("a sell target starts 10% over the best buyer", () => {
  assert.equal(suggestedTargetPrice("sell", 90, 100), 110);
  assert.equal(suggestedTargetPrice("sell", null, 15), 17);
});

test("without a price on that side the suggestion is 10", () => {
  assert.equal(suggestedTargetPrice("buy", null, 40), 10);
  assert.equal(suggestedTargetPrice("sell", 40, undefined), 10);
});

const watched = { side: "buy" as const, targetPrice: 40, enabled: true, lastBestPrice: 45, lastCheckedAt: "2026-01-01T00:00:00Z" };

test("the gap is what the price still has to move, in either direction", () => {
  assert.deepEqual(watchGap(watched), { met: false, gap: 5, label: "Hedefe 5p kaldı" });
  assert.deepEqual(watchGap({ ...watched, side: "sell", lastBestPrice: 32 }), { met: false, gap: 8, label: "Hedefe 8p kaldı" });
  assert.deepEqual(watchGap({ ...watched, lastBestPrice: 40 }), { met: true, gap: 0, label: "Hedef tuttu" });
  assert.deepEqual(watchGap({ ...watched, side: "sell" }), { met: true, gap: 0, label: "Hedef tuttu" });
});

test("the label says why there is no distance", () => {
  assert.equal(watchGap({ ...watched, lastBestPrice: null }).label, "Uygun emir yok");
  assert.equal(watchGap({ ...watched, lastBestPrice: null, lastCheckedAt: null }).label, "Kontrol bekliyor");
  assert.equal(watchGap({ ...watched, enabled: false }).label, "Duraklatıldı");
});

test("the last check reads as a short age", () => {
  const now = Date.parse("2026-01-01T12:00:00Z");
  assert.equal(agoLabel(null, now), "henüz kontrol edilmedi");
  assert.equal(agoLabel("2026-01-01T11:59:30Z", now), "az önce");
  assert.equal(agoLabel("2026-01-01T11:55:00Z", now), "5 dk önce");
  assert.equal(agoLabel("2026-01-01T09:00:00Z", now), "3 sa önce");
});

test("only whole platinum of at least 1 is a price", () => {
  assert.equal(parsePrice("25"), 25);
  for (const bad of ["", "0", "-3", "1.5", "abc", "5000000000"]) assert.equal(parsePrice(bad), null, bad);
});
