import assert from "node:assert/strict";
import { test } from "node:test";
import type { Offer } from "./types.ts";
import {
  formatOfferAge, groupOffersByBuyer, nextActionableOffer, offerAgeSec, offerStage, offerUrgency, queueStats,
} from "./whisperQueue.ts";

const NOW = Date.parse("2026-01-01T12:00:00Z");
const ago = (sec: number) => new Date(NOW - sec * 1000).toISOString();

let lastId = 0;
function offer(ageSec: number, over: Partial<Offer> = {}): Offer {
  return {
    id: ++lastId, at: ago(ageSec), from: "Tenno", item: "Flow", price: 20,
    listedPrice: 20, marketValue: 20, diffPct: 0, accept: true, verdict: "", reply: "", ...over,
  };
}
const players = (offers: Offer[]) => groupOffersByBuyer(offers, NOW).map(g => g.player);

test("an offer without a stage is new", () => {
  assert.equal(offerStage(offer(0)), "new");
  assert.equal(offerStage(offer(0, { stage: "busy" })), "busy");
});

test("the age is whole seconds, 0 for a future or unreadable date", () => {
  assert.equal(offerAgeSec(offer(42.9), NOW), 42);
  assert.equal(offerAgeSec(offer(-30), NOW), 0);
  assert.equal(offerAgeSec(offer(0, { at: "broken" }), NOW), 0);
});

test("the age reads in seconds, minutes, then hours", () => {
  assert.equal(formatOfferAge(0), "0s");
  assert.equal(formatOfferAge(59), "59s");
  assert.equal(formatOfferAge(60), "1m");
  assert.equal(formatOfferAge(3599), "59m");
  assert.equal(formatOfferAge(3600), "1h 0m");
  assert.equal(formatOfferAge(4320), "1h 12m");
});

test("urgency turns at 90 and 240 seconds, never for a finished offer", () => {
  const at = (sec: number) => offerUrgency(offer(sec), NOW);
  assert.deepEqual([0, 89, 90, 239, 240].map(at), ["fresh", "fresh", "warn", "warn", "stale"]);
  assert.equal(offerUrgency(offer(9999, { stage: "done" }), NOW), "fresh");
});

test("one buyer's offers become one group, whatever the letter case", () => {
  const offers = [
    offer(10, { from: " Winter.Mine ", price: 45 }),
    offer(20, { from: "Other" }),
    offer(100, { from: "WINTER.mine", price: 50, accept: false }),
  ];
  const group = groupOffersByBuyer(offers, NOW)[0];
  assert.deepEqual(group, {
    player: "Winter.Mine",
    offers: [offers[0], offers[2]],
    totalPlat: 95,
    pendingCount: 2,
    hasAcceptable: true,
    oldestPendingAt: offers[2].at,
    maxAgeSec: 100,
    urgency: "warn",
    allDone: false,
    bundleInvite: "/invite Winter.Mine",
    bundleSummary: "2 items · 95p",
  });
  assert.equal(groupOffersByBuyer(offers, NOW).length, 2);
});

test("a finished offer no longer ages its group, makes it acceptable or adds to the bundle", () => {
  const [group] = groupOffersByBuyer([
    offer(10, { accept: false, price: 5 }),
    offer(900, { stage: "done", price: 30 }),
  ], NOW);
  assert.equal(group.maxAgeSec, 10);
  assert.equal(group.urgency, "fresh");
  assert.equal(group.hasAcceptable, false);
  assert.equal(group.pendingCount, 1);
  assert.equal(group.totalPlat, 35);
  assert.equal(group.bundleSummary, "1 item · 5p");
});

test("a fully finished group keeps its summary but waits for nothing", () => {
  const [group] = groupOffersByBuyer([offer(900, { stage: "done", price: 30 })], NOW);
  assert.equal(group.allDone, true);
  assert.equal(group.oldestPendingAt, null);
  assert.equal(group.maxAgeSec, 0);
  assert.equal(group.urgency, "fresh");
  assert.equal(group.bundleSummary, "1 item · 30p");
});

test("groups go acceptable, too low, done; the longest waiting first", () => {
  assert.deepEqual(players([
    offer(999, { from: "Done", stage: "done", price: 500 }),
    offer(500, { from: "Low", accept: false }),
    offer(10, { from: "GoodNew" }),
    offer(100, { from: "GoodOld" }),
  ]), ["GoodOld", "GoodNew", "Low", "Done"]);
});

test("on the same wait the bigger total goes first", () => {
  assert.deepEqual(players([offer(50, { from: "Small", price: 10 }), offer(50, { from: "Big", price: 90 })]), ["Big", "Small"]);
});

test("the next offer is the oldest one that is new and acceptable", () => {
  const next = offer(200);
  const offers = [
    offer(10), next,
    offer(300, { stage: "invited" }), offer(400, { stage: "done" }), offer(500, { accept: false }),
    offer(0, { at: "broken" }),
  ];
  assert.equal(nextActionableOffer(offers), next);
  assert.equal(nextActionableOffer(offers.slice(2, 5)), null);
  assert.equal(nextActionableOffer([]), null);
});

test("on the same moment the lower id is next", () => {
  assert.equal(nextActionableOffer([offer(60, { id: 9002 }), offer(60, { id: 9001 })])?.id, 9001);
});

test("the stats leave finished offers out", () => {
  assert.deepEqual(queueStats([
    offer(10, { price: 10 }),
    offer(240, { price: 20, stage: "invited" }),
    offer(239, { price: 40, accept: false }),
    offer(999, { price: 80, stage: "done" }),
  ], NOW), { pending: 3, acceptable: 1, invited: 1, stale: 1, pendingPlat: 30 });
  assert.deepEqual(queueStats([], NOW), { pending: 0, acceptable: 0, invited: 0, stale: 0, pendingPlat: 0 });
});

test("in-game whisper entries without item or price summarize as whispers", () => {
  const [group] = groupOffersByBuyer([offer(15, { from: "TennoBuyer", item: "", price: 0 })], NOW);
  assert.equal(group.bundleSummary, "1 whisper");
  assert.equal(group.hasAcceptable, true);
});

