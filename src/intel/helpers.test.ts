import assert from "node:assert/strict";
import { test } from "node:test";
import {
  buildDonutSlices, estimateManualRiven, filterModFarms, filterPrimeFarms, filterRivens,
  filterRelicAdvisor, formatChance, formatCompact, formatPlat, rivenWhisper, summarizeOwnedRelics,
  type RelicFilter, type RelicSort,
  filterSetArbitrage, summarizeSetArbitrage, type SetArbitrageFilter, type SetArbitrageSort,
  filterStockpileSignals, summarizeStockpileSignals, type StockpileFilter, type StockpileSort,
  filterBaroItems, filterDucanator, filterSyndicateOffers, formatCountdown, parseSyndicates, summarizeDucanator,
  summarizeSyndicateOffers, SYNDICATES,
  type DucanatorFilter, type DucanatorSort, type SyndicateFilter, type SyndicateSort,
} from "./helpers.ts";
import type {
  BaroItemRow, CategoryShare, DucanatorRow, LiveRivenAuction, ModFarmRow, PrimeFarmRow, RelicAdvisorRow, RivenMarketRow,
  SetArbitrageRow, StockpileRow, SyndicateOfferRow,
} from "./types";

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

const relicRow = (name: string, over: Partial<RelicAdvisorRow> = {}, reward = "Forma Blueprint"): RelicAdvisorRow => ({
  name, slug: name, tier: name.split(" ")[0], vaulted: false, best_node: null,
  owned: { intact: 0, exceptional: 0, flawless: 0, radiant: 0, total: 0 },
  solo_intact_ev: 0, solo_radiant_ev: 0, intshare_ev: 0, radshare_ev: 0,
  solo_intact_ducats: 0, solo_radiant_ducats: 0, trace_gain_solo: 0, trace_gain_radshare: 0,
  sealed_intact_price: null, sealed_radiant_price: null, sealed_volume: 0,
  top_reward: null, top_reward_price: 0, verdict: "openIntact", verdict_reason: "",
  rewards: [{ name: reward, slug: null, rarity: "Rare", intact_chance: 2, radiant_chance: 10, price: 0, ducats: 0 }],
  ...over,
});
const owned = (intact: number, radiant: number, flawless = 0) =>
  ({ intact, exceptional: 0, flawless, radiant, total: intact + radiant + flawless });
const ANY: RelicFilter = { query: "", onlyOwned: false, tier: "", vaulted: "all", verdict: "all", sortBy: "radshare" };

test("relics are found by relic or reward name and narrowed by every filter", () => {
  const rows = [
    relicRow("Axi A1", { owned: owned(1, 0), radshare_ev: 30, verdict: "radshare" }, "Ivara Prime Systems"),
    relicRow("Lith S2", { vaulted: true, radshare_ev: 20 }, "Soma Prime Barrel"),
    relicRow("Requiem I", { radshare_ev: 10, verdict: "noData" }, "Lohk"),
  ];
  const names = (over: Partial<RelicFilter>) => filterRelicAdvisor(rows, { ...ANY, ...over }).map(r => r.name);
  assert.deepEqual(names({}), ["Axi A1", "Lith S2", "Requiem I"]);
  assert.deepEqual(names({ query: "  lith s " }), ["Lith S2"]);
  assert.deepEqual(names({ query: "soma prime" }), ["Lith S2"]);
  assert.deepEqual(names({ query: "İVARA" }), ["Axi A1"]);
  assert.deepEqual(names({ query: "ıvara" }), ["Axi A1"]);
  assert.deepEqual(names({ tier: "Requiem" }), ["Requiem I"]);
  assert.deepEqual(names({ vaulted: "vaulted" }), ["Lith S2"]);
  assert.deepEqual(names({ vaulted: "open" }), ["Axi A1", "Requiem I"]);
  assert.deepEqual(names({ verdict: "radshare" }), ["Axi A1"]);
  assert.deepEqual(names({ onlyOwned: true }), ["Axi A1"]);
  assert.deepEqual(names({ onlyOwned: true, tier: "Lith" }), []);
});

test("every relic sort is highest first with missing prices last and names breaking ties", () => {
  const rows = [
    relicRow("Axi A10"),
    relicRow("Axi A2"),
    relicRow("Axi B1", {
      radshare_ev: 1, trace_gain_radshare: 1, sealed_intact_price: 0, solo_radiant_ev: 1,
      solo_intact_ev: 1, solo_intact_ducats: 1, owned: owned(1, 0),
    }),
    relicRow("Axi C1", {
      radshare_ev: 2, trace_gain_radshare: 2, sealed_intact_price: 5, solo_radiant_ev: 2,
      solo_intact_ev: 2, solo_intact_ducats: 2, owned: owned(2, 0),
    }),
  ];
  for (const sortBy of ["radshare", "roi", "sealed", "soloRadiant", "soloIntact", "ducats", "owned"] as RelicSort[]) {
    assert.deepEqual(filterRelicAdvisor(rows, { ...ANY, sortBy }).map(r => r.name),
      ["Axi C1", "Axi B1", "Axi A2", "Axi A10"], sortBy);
  }
  assert.equal(rows[0].name, "Axi A10", "the report is not reordered");
});

test("owned relics are summed up and radiant ones are not offered for refining", () => {
  const rows = [
    relicRow("Axi A1", { owned: owned(2, 1, 1), sealed_intact_price: 10, sealed_radiant_price: 25, radshare_ev: 20, trace_gain_radshare: 8 }),
    relicRow("Axi B1", { owned: owned(0, 3), sealed_intact_price: 4, radshare_ev: 50, trace_gain_radshare: 40 }),
    relicRow("Axi C1", { owned: owned(1, 0), radshare_ev: 1, trace_gain_radshare: 0.5 }),
    relicRow("Axi D1", { sealed_intact_price: 99, radshare_ev: 99, trace_gain_radshare: 99 }),
  ];
  const sum = summarizeOwnedRelics(rows);
  assert.deepEqual([sum.total, sum.intact, sum.radiant], [8, 3, 4]);
  // A1: 3 × 10 + 25; B1 has no radiant price: 3 × 4.
  assert.equal(sum.sealedValue, 67);
  assert.equal(sum.radsharePotential, 4 * 20 + 3 * 50 + 1);
  assert.equal(sum.bestRoi?.name, "Axi A1");
  assert.deepEqual(summarizeOwnedRelics([]),
    { total: 0, intact: 0, radiant: 0, sealedValue: 0, radsharePotential: 0, bestRoi: null });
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

const setRow = (name: string, over: Partial<SetArbitrageRow> = {}): SetArbitrageRow => ({
  name, slug: name, set_price: 100, parts_sum: 100, diff: 0, margin_pct: 0, profit_per_trade: 0, set_volume: 0,
  set_daily_vol: 0, bottleneck_daily_vol: 0, bottleneck_part: name, liquidity: "low", verdict: "fair", vaulted: false,
  exact_recipe: true, total_part_copies: 4, owned_copies: 0, missing_cost: 0, parts: [], ...over,
});

const part = (name: string) =>
  ({ name, slug: name, qty: 1, unit_price: 1, total_price: 1, volume: 0, daily_volume: 0, owned: 0 });

const SETS = [
  setRow("Ash Prime Set", {
    diff: 30, margin_pct: 20, verdict: "assemble", liquidity: "high", bottleneck_daily_vol: 9, set_price: 180,
    owned_copies: 1, missing_cost: 60, parts: [part("Ash Prime Systems Blueprint")],
  }),
  setRow("Inaros Prime Set", {
    diff: -50, margin_pct: 60, verdict: "partOut", liquidity: "medium", bottleneck_daily_vol: 2, set_price: 80,
    vaulted: true, owned_copies: 3, missing_cost: 10, parts: [part("Inaros Prime Chassis Blueprint")],
  }),
  setRow("Braton Prime Set", {
    diff: 90, margin_pct: 90, verdict: "assemble", bottleneck_daily_vol: 0.2, set_price: 300,
    parts: [part("Braton Prime Stock")],
  }),
  setRow("Carrier Prime Set", { diff: 2, margin_pct: 2, set_price: 50, parts: [part("Carrier Prime Carapace")] }),
];

const ALL: SetArbitrageFilter = {
  query: "", verdict: "all", liquidity: "all", vaulted: "all", onlyOwned: false, sortBy: "absProfit",
};
const setNames = (over: Partial<SetArbitrageFilter>) =>
  filterSetArbitrage(SETS, { ...ALL, ...over }).map(r => r.name.split(" ")[0]);

test("set arbitrage rows are filtered by direction, liquidity, vault, inventory and text", () => {
  assert.deepEqual(setNames({ verdict: "assemble" }), ["Braton", "Ash"]);
  assert.deepEqual(setNames({ verdict: "partOut" }), ["Inaros"]);
  assert.deepEqual(setNames({ verdict: "fair" }), ["Carrier"]);
  assert.deepEqual(setNames({ liquidity: "high" }), ["Ash"]);
  assert.deepEqual(setNames({ liquidity: "mediumPlus" }), ["Inaros", "Ash"]);
  assert.deepEqual(setNames({ liquidity: "low" }), ["Braton", "Carrier"]);
  assert.deepEqual(setNames({ vaulted: "vaulted" }), ["Inaros"]);
  assert.deepEqual(setNames({ vaulted: "open" }), ["Braton", "Ash", "Carrier"]);
  assert.deepEqual(setNames({ onlyOwned: true }), ["Inaros", "Ash"]);
  // Set and part names, with either Turkish i.
  assert.deepEqual(setNames({ query: "  İNAROS " }), ["Inaros"]);
  assert.deepEqual(setNames({ query: "carrıer" }), ["Carrier"]);
  assert.deepEqual(setNames({ query: "stock" }), ["Braton"]);
  assert.deepEqual(setNames({ query: "yok" }), []);
});

test("set arbitrage sorts seven ways without touching the input", () => {
  const before = SETS.map(r => r.name);
  const expected: Record<SetArbitrageSort, string[]> = {
    absProfit: ["Braton", "Inaros", "Ash", "Carrier"],
    assemble: ["Braton", "Ash", "Carrier", "Inaros"],
    partOut: ["Inaros", "Carrier", "Ash", "Braton"],
    margin: ["Braton", "Inaros", "Ash", "Carrier"],
    liquidity: ["Ash", "Inaros", "Braton", "Carrier"],
    setPrice: ["Braton", "Ash", "Inaros", "Carrier"],
    completion: ["Inaros", "Ash", "Braton", "Carrier"],
  };
  for (const [sortBy, names] of Object.entries(expected)) {
    assert.deepEqual(setNames({ sortBy: sortBy as SetArbitrageSort }), names, sortBy);
  }
  assert.deepEqual(SETS.map(r => r.name), before);
});

test("the set summary prefers liquid opportunities and finds the nearest set", () => {
  const sum = summarizeSetArbitrage(SETS);
  // Braton's gap is wider, but it hardly sells.
  assert.equal(sum.bestAssemble?.name, "Ash Prime Set");
  assert.equal(sum.bestPartOut?.name, "Inaros Prime Set");
  assert.deepEqual([sum.opportunities, sum.ownedSets, sum.nearest?.name], [3, 2, "Inaros Prime Set"]);

  // With nothing liquid, the slow one is better than none.
  assert.equal(summarizeSetArbitrage([SETS[2], SETS[3]]).bestAssemble?.name, "Braton Prime Set");
  assert.deepEqual(summarizeSetArbitrage([]),
    { bestAssemble: null, bestPartOut: null, opportunities: 0, ownedSets: 0, nearest: null });
});

const stock = (name: string, over: Partial<StockpileRow>): StockpileRow => ({
  name, slug: name, category: "primeSet", signal: "buyDip", signal_reason: "", latest_price: 50, sma_price: 60, dev_pct: 0,
  z_score: 0, period_min: 40, period_max: 80, range_pos_pct: 25, support_price: 45, resistance_price: 75, avg_daily_vol: 5,
  vol_trend_pct: 0, vaulted: false, owned: 0, history: [], ...over,
});

const STOCK = [
  stock("Inaros Prime Set", { signal: "strongBuy", z_score: -1.4, dev_pct: -30, latest_price: 90, avg_daily_vol: 3 }),
  stock("Arcane Energize", { category: "arcane", z_score: -2, dev_pct: -8, latest_price: 70, avg_daily_vol: 40, owned: 1 }),
  stock("Soma Prime Barrel", { category: "primePart", z_score: -1, dev_pct: -9, latest_price: 20, avg_daily_vol: 9, vaulted: true }),
  stock("Ash Prime Set", { signal: "sellPeak", z_score: 1.5, dev_pct: 20, latest_price: 120, avg_daily_vol: 6, owned: 2 }),
  stock("Axi V1 Relic", { category: "relic", signal: "sellPeak", z_score: 2.2, dev_pct: 14, latest_price: 30, avg_daily_vol: 7, vaulted: true }),
  stock("Condition Overload", { category: "mod", signal: "watchRise", z_score: 2.5, dev_pct: 10, latest_price: 25, avg_daily_vol: 8 }),
];
const ANY_STOCK: StockpileFilter = { query: "", signal: "all", category: "all", vaulted: "all", onlyOwned: false, sortBy: "deepestDip" };
const stockNames = (over: Partial<StockpileFilter>) =>
  filterStockpileSignals(STOCK, { ...ANY_STOCK, ...over }).map(r => r.name.split(" ")[0]);

test("stockpile signals are narrowed by signal, category, vault, inventory and text", () => {
  assert.equal(stockNames({}).length, 6);
  assert.deepEqual(stockNames({ signal: "strongBuy" }), ["Inaros"]);
  assert.deepEqual(stockNames({ signal: "sellPeak" }), ["Ash", "Axi"]);
  assert.deepEqual(stockNames({ category: "arcane" }), ["Arcane"]);
  assert.deepEqual(stockNames({ vaulted: "vaulted" }), ["Soma", "Axi"]);
  assert.deepEqual(stockNames({ vaulted: "open" }), ["Arcane", "Inaros", "Ash", "Condition"]);
  assert.deepEqual(stockNames({ onlyOwned: true }), ["Arcane", "Ash"]);
  assert.deepEqual(stockNames({ query: "  İNAROS " }), ["Inaros"]);
  assert.deepEqual(stockNames({ query: "condıtıon" }), ["Condition"]);
  assert.deepEqual(stockNames({ query: "prime", signal: "sellPeak", onlyOwned: true }), ["Ash"]);
  assert.deepEqual(stockNames({ query: "yok" }), []);
});

test("stockpile signals sort five ways without touching the input", () => {
  const before = STOCK.map(r => r.name);
  const expected: Record<StockpileSort, string[]> = {
    deepestDip: ["Arcane", "Inaros", "Soma", "Ash", "Axi", "Condition"],
    highestPeak: ["Condition", "Axi", "Ash", "Soma", "Inaros", "Arcane"],
    devPct: ["Inaros", "Ash", "Axi", "Condition", "Soma", "Arcane"],
    volume: ["Arcane", "Soma", "Condition", "Axi", "Ash", "Inaros"],
    price: ["Ash", "Inaros", "Arcane", "Axi", "Condition", "Soma"],
  };
  for (const [sortBy, names] of Object.entries(expected)) {
    assert.deepEqual(stockNames({ sortBy: sortBy as StockpileSort }), names, sortBy);
  }
  assert.deepEqual(STOCK.map(r => r.name), before);
  // Equal rows fall back to the name.
  assert.deepEqual(filterStockpileSignals([stock("B", {}), stock("A", {})], ANY_STOCK).map(r => r.name), ["A", "B"]);
});

test("the stockpile summary prefers clear signals", () => {
  const sum = summarizeStockpileSignals(STOCK);
  // Energize has the lower z-score, but only the milder signal.
  assert.equal(sum.bestDip?.name, "Inaros Prime Set");
  assert.equal(sum.vaultedDip?.name, "Soma Prime Barrel");
  // A rise is not a reason to sell yet.
  assert.equal(sum.bestPeak?.name, "Axi V1 Relic");
  assert.deepEqual(sum.ownedPeaks.map(r => r.name), ["Ash Prime Set"]);
  assert.deepEqual([sum.ownedPeakValue, sum.ownedRows], [240, 2]);

  assert.equal(summarizeStockpileSignals(STOCK.slice(1)).bestDip?.name, "Arcane Energize");
  assert.deepEqual(summarizeStockpileSignals([]),
    { bestDip: null, vaultedDip: null, bestPeak: null, ownedPeaks: [], ownedPeakValue: 0, ownedRows: 0 });
});

const offer = (name: string, over: Partial<SyndicateOfferRow>): SyndicateOfferRow => ({
  name, slug: name, kind: "augment", warframe: null, syndicates: [], standing_cost: 25_000, median: 10, daily_volume: 1,
  plat_per_25k: 10, liquidity: "low", ...over,
});

const OFFERS = [
  offer("Mesa's Waltz", {
    warframe: "Mesa", syndicates: ["steel_meridian", "cephalon_suda"], median: 20, plat_per_25k: 20, daily_volume: 9, liquidity: "high",
  }),
  offer("Infiltrate", { warframe: "Ivara", syndicates: ["new_loka", "perrin_sequence"], median: 15, plat_per_25k: 15, daily_volume: 25, liquidity: "high" }),
  offer("Rakta Cernos", { kind: "weapon", syndicates: ["red_veil"], standing_cost: 125_000, median: 50, plat_per_25k: 10, daily_volume: 2, liquidity: "medium" }),
  offer("Archon Vitality", { kind: "special", syndicates: ["kahl"], median: 40, plat_per_25k: 40, daily_volume: 0.25 }),
];
const ANY_OFFER: SyndicateFilter = { query: "", syndicates: [], kind: "all", liquidity: "all", sortBy: "price" };
const offerNames = (over: Partial<SyndicateFilter>) =>
  filterSyndicateOffers(OFFERS, { ...ANY_OFFER, ...over }).map(r => r.name.split(" ")[0]);

test("syndicate offers match any of the chosen syndicates, none chosen being all", () => {
  assert.deepEqual(offerNames({}), ["Rakta", "Archon", "Mesa's", "Infiltrate"]);
  assert.deepEqual(offerNames({ syndicates: ["cephalon_suda"] }), ["Mesa's"]);
  // Both of its sellers chosen: still one row.
  assert.deepEqual(offerNames({ syndicates: ["cephalon_suda", "steel_meridian", "red_veil"] }), ["Rakta", "Mesa's"]);
  assert.deepEqual(offerNames({ syndicates: ["simaris"] }), []);
});

test("syndicate offers are found by item or warframe name and narrowed by kind and liquidity", () => {
  assert.deepEqual(offerNames({ query: " İvara " }), ["Infiltrate"]);
  assert.deepEqual(offerNames({ query: "ıvara" }), ["Infiltrate"]);
  assert.deepEqual(offerNames({ query: "Mesa" }), ["Mesa's"]);
  assert.deepEqual(offerNames({ query: "İNFILTRATE" }), ["Infiltrate"]);
  assert.deepEqual(offerNames({ query: "ivara", syndicates: ["red_veil"] }), []);
  assert.deepEqual(offerNames({ kind: "weapon" }), ["Rakta"]);
  assert.deepEqual(offerNames({ liquidity: "high" }), ["Mesa's", "Infiltrate"]);
  assert.deepEqual(offerNames({ liquidity: "mediumPlus" }), ["Rakta", "Mesa's", "Infiltrate"]);
});

test("syndicate offers sort four ways without touching the input", () => {
  const before = OFFERS.map(r => r.name);
  const expected: Record<SyndicateSort, string[]> = {
    price: ["Rakta", "Archon", "Mesa's", "Infiltrate"],
    platPer25k: ["Archon", "Mesa's", "Infiltrate", "Rakta"],
    // 75, 60, 20 and 14.1.
    score: ["Infiltrate", "Mesa's", "Archon", "Rakta"],
    volume: ["Infiltrate", "Mesa's", "Rakta", "Archon"],
  };
  for (const [sortBy, names] of Object.entries(expected)) {
    assert.deepEqual(offerNames({ sortBy: sortBy as SyndicateSort }), names, sortBy);
  }
  assert.deepEqual(OFFERS.map(r => r.name), before);
});

test("the syndicate summary keeps to the chosen syndicates and prefers what sells", () => {
  const names = (syndicates: string[]) => {
    const { priciest, efficient, fastest } = summarizeSyndicateOffers(OFFERS, syndicates);
    return [priciest, efficient, fastest].map(r => r?.name.split(" ")[0]);
  };
  // The archon mod yields the most, but hardly sells.
  assert.deepEqual(names([]), ["Rakta", "Mesa's", "Infiltrate"]);
  assert.deepEqual(names(["kahl"]), ["Archon", "Archon", "Archon"]);
  assert.deepEqual(names(["simaris"]), [undefined, undefined, undefined]);
  // Bought with Kahl's Stock, so it has no yield per standing.
  const stock = summarizeSyndicateOffers([offer("Archon Flow", { syndicates: ["kahl"], plat_per_25k: 0 })], ["kahl"]);
  assert.deepEqual([stock.priciest?.name, stock.efficient], ["Archon Flow", null]);
});

test("remembered syndicates survive only if they are known", () => {
  assert.equal(SYNDICATES.filter(s => s.group === "main").length, 6);
  assert.equal(new Set(SYNDICATES.map(s => s.id)).size, 8);
  assert.deepEqual(parseSyndicates('["red_veil","gone",3,"kahl"]'), ["red_veil", "kahl"]);
  for (const raw of [null, "", "{", "null", '"red_veil"', "{}"]) assert.deepEqual(parseSyndicates(raw), []);
});

const ducat = (name: string, over: Partial<DucanatorRow>): DucanatorRow =>
  ({ name, slug: name, ducats: 45, median: 5, daily_volume: 2, ducats_per_plat: 9, plat_per_100_ducats: 11.1, owned: 0, ...over });

const DUCATS = [
  ducat("Ivara Prime Systems", { ducats: 100, median: 10, ducats_per_plat: 10, daily_volume: 8 }),
  ducat("Ash Prime Chassis", { ducats: 65, median: 5, ducats_per_plat: 13, daily_volume: 3, owned: 2 }),
  ducat("Braton Prime Stock", { ducats: 15, median: 1, ducats_per_plat: 15, daily_volume: 1 }),
  ducat("Soma Prime Barrel", { ducats: 100, median: 8, ducats_per_plat: 12.5, daily_volume: 5, owned: 1 }),
];
const ANY_DUCAT: DucanatorFilter = { query: "", ducats: null, onlyOwned: false, sortBy: "ducatsPerPlat" };
const ducatNames = (over: Partial<DucanatorFilter>) =>
  filterDucanator(DUCATS, { ...ANY_DUCAT, ...over }).map(r => r.name.split(" ")[0]);

test("ducanator rows are narrowed by band, inventory and text, and sort four ways", () => {
  assert.deepEqual(ducatNames({ ducats: 100 }), ["Soma", "Ivara"]);
  assert.deepEqual(ducatNames({ ducats: 25 }), []);
  assert.deepEqual(ducatNames({ onlyOwned: true }), ["Ash", "Soma"]);
  assert.deepEqual(ducatNames({ query: "İVARA" }), ["Ivara"]);
  assert.deepEqual(ducatNames({ query: "prime", ducats: 100, onlyOwned: true }), ["Soma"]);

  const expected: Record<DucanatorSort, string[]> = {
    ducatsPerPlat: ["Braton", "Ash", "Soma", "Ivara"],
    volume: ["Ivara", "Soma", "Ash", "Braton"],
    price: ["Ivara", "Soma", "Ash", "Braton"],
    // Equal ducats: the better deal first.
    ducats: ["Soma", "Ivara", "Ash", "Braton"],
  };
  for (const [sortBy, names] of Object.entries(expected)) {
    assert.deepEqual(ducatNames({ sortBy: sortBy as DucanatorSort }), names, sortBy);
  }
  assert.equal(DUCATS[0].name, "Ivara Prime Systems", "the report is not reordered");
});

test("the ducanator summary prefers liquid parts", () => {
  const sum = summarizeDucanator(DUCATS);
  assert.deepEqual([sum.best?.name, sum.liquid, sum.ownedRows], ["Ash Prime Chassis", 3, 2]);
  assert.equal(summarizeDucanator([DUCATS[2]]).best?.name, "Braton Prime Stock");
  assert.deepEqual(summarizeDucanator([]), { best: null, liquid: 0, ownedRows: 0 });
});

test("Baro's items can be limited to tradable and missing ones", () => {
  const item = (name: string, tradable: boolean, owned: number): BaroItemRow => ({
    name, slug: null, ducats: 100, credits: 1, tradable, median_price: null, daily_volume: 0, plat_per_100_ducats: null,
    implied_plat_cost: null, net_profit: null, owned, verdict: "skip",
  });
  const rows = [item("A", true, 1), item("B", false, 0), item("C", true, 0)];
  const names = (tradable: boolean, missing: boolean) => filterBaroItems(rows, tradable, missing).map(r => r.name).join("");
  assert.deepEqual([names(false, false), names(true, false), names(false, true), names(true, true)], ["ABC", "AC", "BC", "C"]);
});

test("a countdown shows its two largest units", () => {
  const now = Date.parse("2026-12-26T12:00:00Z");
  assert.equal(formatCountdown("2026-12-28T17:30:00Z", now), "2 gün 5 sa");
  assert.equal(formatCountdown("2026-12-27T12:00:00Z", now), "1 gün 0 sa");
  assert.equal(formatCountdown("2026-12-26T16:18:59Z", now), "4 sa 18 dk");
  assert.equal(formatCountdown("2026-12-26T12:12:00Z", now), "12 dk");
  assert.equal(formatCountdown("2026-12-26T12:00:30Z", now), "1 dk'dan az");
  for (const iso of [null, "", "bozuk", "2026-12-26T12:00:00Z", "2026-12-25T12:00:00Z"]) {
    assert.equal(formatCountdown(iso, now), "—");
  }
});
