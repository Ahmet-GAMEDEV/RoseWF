import assert from "node:assert/strict";
import { test } from "node:test";
import { busyWhisper, buyerWhisper, detail, inviteWhisper, lineValue, parseSlugs, plural, signed, totalValue } from "./format.ts";
import type { SellLine } from "./types.ts";

const line = (over: Partial<SellLine> = {}): SellLine => ({
  key: "k", slug: "s", name: "Serration", kind: "mod", rank: null, subtype: null, quantity: 1, price: 10, value: 10,
  weekly: 1, trendPct: 0, trend: "stable", marginNote: null, reason: "", buyer: null, ...over,
});
const buyer = { user: "Tenno", price: 25 };
const whisper = (name: string) => `/w Tenno Hi! I want to sell: "${name}" for 25 platinum. (warframe.market)`;

test("whisper names a plain item as it is", () => {
  assert.equal(buyerWhisper(line(), buyer), whisper("Serration"));
});

test("whisper adds rank, including rank 0", () => {
  assert.equal(buyerWhisper(line({ rank: 10 }), buyer), whisper("Serration (rank 10)"));
  assert.equal(buyerWhisper(line({ rank: 0 }), buyer), whisper("Serration (rank 0)"));
});

test("whisper adds a relic's refinement", () => {
  const relic = line({ name: "Axi A1 Relic", kind: "relic", subtype: "radiant" });
  assert.equal(buyerWhisper(relic, buyer), whisper("Axi A1 Relic (radiant)"));
});

test("whisper adds rank before subtype", () => {
  assert.equal(buyerWhisper(line({ rank: 3, subtype: "radiant" }), buyer), whisper("Serration (rank 3, radiant)"));
});

test("the invite command names the player without stray spaces", () => {
  assert.equal(inviteWhisper("Tenno"), "/invite Tenno");
  assert.equal(inviteWhisper("  Winter.Mine \n"), "/invite Winter.Mine");
});

test("the busy reply names the player on a single line", () => {
  assert.equal(busyWhisper("  Tenno "), "/w Tenno Hi! In a mission right now, 2 min please!");
  assert.equal(busyWhisper("Ten\r\n/quit\u2028x"), "/w Ten /quit x Hi! In a mission right now, 2 min please!");
});

test("there is no busy reply without a name", () => {
  for (const name of ["", "   ", "\n\t\u0000"]) assert.equal(busyWhisper(name), "");
});

test("slugs are split, lowered and named once", () => {
  assert.deepEqual(parseSlugs(" Primed_Flow, arcane_energize;\nprimed_flow ,, "), ["primed_flow", "arcane_energize"]);
  assert.deepEqual(parseSlugs("  "), []);
});

test("a count of one is singular", () => {
  assert.deepEqual([0, 1, 2].map(n => plural(n, "trade")), ["0 trades", "1 trade", "2 trades"]);
  assert.equal(plural(2, "entry", "entries"), "2 entries");
});

test("values and signs", () => {
  assert.equal(lineValue(line({ price: 7, quantity: 3 })), 21);
  assert.equal(totalValue([]), 0);
  assert.equal(totalValue([line({ price: 7, quantity: 3 }), line()]), 31);
  assert.deepEqual([signed(5), signed(0), signed(-5)], ["+5p", "0p", "-5p"]);
  assert.equal(detail(line({ rank: 0, subtype: "intact" })), "Mod · rank 0 · intact");
});
