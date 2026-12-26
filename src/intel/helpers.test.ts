import assert from "node:assert/strict";
import { test } from "node:test";
import {
  buildDonutSlices, estimateManualRiven, filterModFarms, filterPrimeFarms, filterRivens,
  formatChance, formatCompact, formatPlat, rivenWhisper,
} from "./helpers.ts";
import type { CategoryShare, LiveRivenAuction, ModFarmRow, PrimeFarmRow, RivenMarketRow } from "./types";

const share = (category: CategoryShare["category"], turnover: number, volume: number): CategoryShare =>
  ({ category, label: category, turnover, volume, turnover_pct: 0, volume_pct: 0, item_count: 1, avg_price: 0 });

const riven = (weapon: string, over: Partial<RivenMarketRow> = {}): RivenMarketRow => ({
  weapon, weapon_slug: weapon.toLowerCase(), item_type: "Rifle Riven Mod",
  unrolled_median: 40, unrolled_avg: 50, rolled_median: 100, rolled_avg: 110,
  min: 5, max: 5000, stddev: 20, popularity: 1, headline_price: 100, ...over,
});

test("donut slices skip empty categories and fill the circle exactly once", () => {
  const shares = [share("arcane", 300, 1), share("mod", 0, 3), share("relic", 100, 0), share("other", NaN, -2)];
  const turnover = buildDonutSlices(shares, "turnover");
  assert.deepEqual(turnover.map(s => [s.category, s.pct, s.offset]), [["arcane", 75, 0], ["relic", 25, 75]]);
  assert.deepEqual(buildDonutSlices(shares, "volume").map(s => [s.category, s.value]), [["arcane", 1], ["mod", 3]]);

  const thirds = buildDonutSlices([share("arcane", 1, 1), share("mod", 1, 1), share("relic", 1, 1)], "turnover");
  const last = thirds[2];
  assert.ok(last.offset + last.pct <= 100 && last.offset + last.pct > 99.999);
  assert.equal(new Set(thirds.map(s => s.color)).size, 3);

  assert.deepEqual(buildDonutSlices([share("mod", 0, 0)], "turnover"), []);
  assert.deepEqual(buildDonutSlices([], "volume"), []);
});

test("a manual riven estimate matches the backend's sums", () => {
  const band = (e: ReturnType<typeof estimateManualRiven>) => [e.min, e.typical, e.high];
  // The same numbers as `owned_rivens_are_priced_by_weapon_rerolls_and_stat_count`.
  assert.deepEqual(band(estimateManualRiven(riven("Soma"), false, 2, 0)), [22, 36, 63]);
  assert.deepEqual(band(estimateManualRiven(riven("Soma"), true, 3, 1)), [75, 125, 163]);
  assert.deepEqual(band(estimateManualRiven(riven("Soma"), true, 3, 0)), [66, 110, 143]);
  assert.match(estimateManualRiven(riven("Soma"), true, 3, 1).note, /rolled medyanı · 3\+\/1- çarpanı ×1\.25/);
});

test("a manual riven estimate copes with missing data and keeps the band ordered", () => {
  const noRolls = riven("Soma", { rolled_median: null, rolled_avg: null });
  const fallback = estimateManualRiven(noRolls, true, 2, 1);
  assert.equal(fallback.typical, 44);
  assert.match(fallback.note, /unrolled medyanı · rolled verisi yok/);

  const none = estimateManualRiven(riven("Soma", { rolled_median: null, unrolled_median: null }), false, 2, 0);
  assert.deepEqual([none.min, none.typical, none.high], [null, null, null]);
  assert.match(none.note, /verisi yok/);

  // A minimum above and a maximum below the typical price cannot cross it.
  const odd = estimateManualRiven(riven("Soma", { min: 500, max: 10 }), false, 2, 0);
  assert.deepEqual([odd.min, odd.typical, odd.high], [36, 36, 36]);
});

const prime = (name: string, vaulted: boolean, relic: string): PrimeFarmRow => ({
  name, slug: name, median: 10, volume: 1, turnover: 10, vaulted,
  relics: [{ relic_name: relic, rarity: "Rare", intact_chance: 2, radiant_chance: 10, vaulted, best_node: null }],
});

test("prime farms can hide vaulted parts and are found by part or relic", () => {
  const rows = [prime("Ash Prime Systems", false, "Axi A1"), prime("Soma Prime Barrel", true, "Lith S2")];
  const names = (query: string, open: boolean) => filterPrimeFarms(rows, query, open).map(r => r.name);
  assert.deepEqual(names("", false), ["Ash Prime Systems", "Soma Prime Barrel"]);
  assert.deepEqual(names("", true), ["Ash Prime Systems"]);
  assert.deepEqual(names("lith s2", false), ["Soma Prime Barrel"]);
  assert.deepEqual(names("lith s2", true), []);
  assert.deepEqual(names("  SYSTEMS ", true), ["Ash Prime Systems"]);
});

test("riven search folds Turkish i and filters by type", () => {
  const rows = [riven("Ignis"), riven("Boltor"), riven("Kronen", { item_type: "Melee Riven Mod" })];
  const names = (query: string, type = "") => filterRivens(rows, query, type, "headline").map(r => r.weapon);
  assert.deepEqual(names("İGN"), ["Ignis"]);
  assert.deepEqual(names("ıgnis"), ["Ignis"]);
  assert.deepEqual(names("", "Melee"), ["Kronen"]);
  assert.deepEqual(names("ign", "Melee"), []);
});

test("rivens are sorted highest first with missing values last", () => {
  const rows = [
    riven("A", { headline_price: 10, popularity: 3, unrolled_median: null, rolled_median: 9, max: 1 }),
    riven("B", { headline_price: 30, popularity: 1, unrolled_median: 5, rolled_median: null, max: 2 }),
    riven("C", { headline_price: 20, popularity: 2, unrolled_median: 7, rolled_median: 4, max: 3 }),
  ];
  const order = (by: Parameters<typeof filterRivens>[3]) => filterRivens(rows, "", "", by).map(r => r.weapon).join("");
  assert.equal(order("headline"), "BCA");
  assert.equal(order("popularity"), "ACB");
  assert.equal(order("unrolled"), "CBA");
  assert.equal(order("rolled"), "ACB");
  assert.equal(order("max"), "CBA");
  assert.equal(rows.map(r => r.weapon).join(""), "ABC", "the report is not reordered");
});

test("mod farms are sorted by score, price or volume and found by source", () => {
  const mod = (name: string, median: number, volume: number, location: string): ModFarmRow =>
    ({ name, slug: name, median, volume, turnover: median * volume, sources: [{ location, chance: 1 }] });
  const rows = [mod("Cheap", 10, 400, "Lancer"), mod("Dear", 90, 4, "Drekar"), mod("Mid", 40, 36, "Lua / Apollo")];
  const names = (by: Parameters<typeof filterModFarms>[2], query = "") => filterModFarms(rows, query, by).map(r => r.name);
  assert.deepEqual(names("score"), ["Mid", "Cheap", "Dear"]);
  assert.deepEqual(names("price"), ["Dear", "Mid", "Cheap"]);
  assert.deepEqual(names("volume"), ["Cheap", "Mid", "Dear"]);
  assert.deepEqual(names("score", "apollo"), ["Mid"]);
});

test("numbers and chances read as expected", () => {
  assert.equal(formatPlat(1234.4), "1.234p");
  assert.equal(formatPlat(null), "—");
  assert.equal(formatPlat(NaN), "—");
  assert.equal(formatCompact(950), "950");
  assert.equal(formatCompact(12_345), "12,3 B");
  assert.equal(formatCompact(999_999), "1 Mn");
  assert.equal(formatCompact(4_500_000), "4,5 Mn");
  assert.equal(formatChance(14.29), "%14.3");
  assert.equal(formatChance(0.052), "%0.05");
  assert.equal(formatChance(null), "—");
});

test("a riven whisper is one line, and empty without a seller", () => {
  const auction: LiveRivenAuction = {
    id: "1", buyout_price: 120, starting_price: 90, top_bid: null, rerolls: 0, mod_rank: 0, mastery_level: 8,
    polarity: "madurai", name: "visi-cron", attributes: [], owner_name: "Seller", owner_status: "ingame",
  };
  assert.equal(rivenWhisper("Soma", auction), "/w Seller Hi! I want to buy your Soma visi-cron riven for 120 platinum. (warframe.market)");
  assert.ok(!/[\r\n]/.test(rivenWhisper("Soma", { ...auction, name: "a\n/quit" })));
  assert.equal(rivenWhisper("Soma", { ...auction, owner_name: null }), "");
});
