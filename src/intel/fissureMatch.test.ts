import assert from "node:assert/strict";
import { test } from "node:test";
import {
  acceptedTiers, bestFissureNow, formatRemaining, matchFissuresWithRelics, relicValueForMode, remainingSeconds,
  type FissureMatchOptions, type LiveFissure,
} from "./fissureMatch.ts";
import type { RelicAdvisorRow } from "./types.ts";

const NOW = Date.parse("2026-12-27T12:00:00Z");
const inSeconds = (s: number) => new Date(NOW + s * 1000).toISOString();

const fissure = (id: string, over: Partial<LiveFissure> = {}): LiveFissure => ({
  id, node: `${id} (Void)`, mission_type: "Capture", tier: "Axi", tier_num: 4, enemy: "Corrupted",
  expiry: inSeconds(1800), is_hard: false, is_storm: false, est_minutes: 3, speed_tag: "medium", ...over,
});

const relic = (name: string, owned = 0, over: Partial<RelicAdvisorRow> = {}): RelicAdvisorRow => ({
  name, slug: `${name.toLowerCase().replace(" ", "_")}_relic`, tier: name.split(" ")[0], vaulted: false, best_node: null,
  owned: { intact: owned, exceptional: 0, flawless: 0, radiant: 0, total: owned },
  solo_intact_ev: 5, solo_radiant_ev: 8, intshare_ev: 10, radshare_ev: 20, solo_intact_ducats: 30, solo_radiant_ducats: 40,
  trace_gain_solo: 3, trace_gain_radshare: 10, sealed_intact_price: 4, sealed_radiant_price: null, sealed_volume: 10,
  top_reward: null, top_reward_price: 0, verdict: "noData", verdict_reason: "", rewards: [], ...over,
});

const ALL: FissureMatchOptions = {
  onlyOwned: false, mode: "radshare", includeStorm: true, steelPath: "all", tier: "all", nowMs: NOW,
};
const match = (fissures: LiveFissure[], relics: RelicAdvisorRow[], over: Partial<FissureMatchOptions> = {}) =>
  matchFissuresWithRelics(fissures, relics, { ...ALL, ...over });
const ids = (fissures: LiveFissure[], over: Partial<FissureMatchOptions> = {}, relics = [relic("Axi A1", 1)]) =>
  match(fissures, relics, over).map(m => m.fissure.id);
const names = (relics: RelicAdvisorRow[], over: Partial<FissureMatchOptions> = {}, tier = "Axi") =>
  match([fissure("F", { tier })], relics, over)[0].topRelics.map(p => p.relic.name);

test("Omnia opens the four eras but never Requiem", () => {
  assert.deepEqual(acceptedTiers("oMNIA"), ["Lith", "Meso", "Neo", "Axi"]);
  assert.deepEqual(acceptedTiers("Requiem"), ["Requiem"]);
  const requiem = relic("Requiem I", 9, { radshare_ev: 999 });
  for (const era of ["Lith", "Meso", "Neo", "Axi"]) {
    assert.deepEqual(names([requiem, relic(`${era} A1`, 1)], {}, "Omnia"), [`${era} A1`]);
  }
  // Neither as a fallback nor in the count of owned copies.
  const [alone] = match([fissure("F", { tier: "Omnia" })], [requiem]);
  assert.deepEqual([alone.topRelics, alone.ownedMatchCount, alone.usedCatalogFallback], [[], 0, false]);
  assert.deepEqual(names([requiem, relic("Axi A1", 1)], {}, "Requiem"), ["Requiem I"]);
});

test("the tiers of relics and fissures match in any case", () => {
  assert.deepEqual(names([relic("Axi A1", 1, { tier: "AXI" })], {}, "axi"), ["Axi A1"]);
});

test("only owned relics are listed when asked for", () => {
  const relics = [relic("Axi A1", 0, { radshare_ev: 90 }), relic("Axi B1", 2), relic("Axi C1", 3, { radshare_ev: 0 })];
  assert.deepEqual(names(relics, { onlyOwned: true }), ["Axi B1"]);
  const [none] = match([fissure("F")], [relics[0]], { onlyOwned: true });
  assert.deepEqual([none.topRelics, none.estPerHour, none.usedCatalogFallback], [[], 0, false]);
  // Unpriced copies still count as owned.
  assert.equal(match([fissure("F")], relics, { onlyOwned: true })[0].ownedMatchCount, 5);
});

test("the catalog steps in only for an era without owned relics", () => {
  const relics = [relic("Axi A1", 0, { radshare_ev: 90 }), relic("Axi B1", 2), relic("Lith A1")];
  const byId = new Map(match([fissure("axi"), fissure("lith", { tier: "Lith" })], relics).map(m => [m.fissure.id, m]));
  assert.equal(byId.get("axi")!.usedCatalogFallback, false);
  assert.deepEqual(byId.get("axi")!.topRelics.map(p => p.relic.name), ["Axi B1"]);
  assert.equal(byId.get("lith")!.usedCatalogFallback, true);
  assert.equal(byId.get("lith")!.topRelics[0].usedCatalogFallback, true);
  assert.equal(byId.get("lith")!.ownedMatchCount, 0);
  assert.equal(match([fissure("F")], [])[0].usedCatalogFallback, false);
});

test("the best three relics go by value, then copies, then name", () => {
  const relics = [relic("Axi A10", 1), relic("Axi A2", 1), relic("Axi Z1", 5), relic("Axi B1", 1, { radshare_ev: 50 })];
  assert.deepEqual(names(relics), ["Axi B1", "Axi Z1", "Axi A2"]);
});

test("a fast capture beats a slow survival with a dearer relic", () => {
  const matched = match(
    [fissure("survival", { mission_type: "Survival", est_minutes: 5 }), fissure("capture", { tier: "Lith", est_minutes: 1.5 })],
    [relic("Axi A1", 1, { radshare_ev: 30 }), relic("Lith A1", 1, { radshare_ev: 12 })],
  );
  assert.deepEqual(matched.map(m => [m.fissure.id, m.bestValuePerRun, m.estPerHour]), [["capture", 12, 480], ["survival", 30, 360]]);
  assert.equal(bestFissureNow(matched)?.fissure.id, "capture");
});

test("without a duration there is no hourly rate", () => {
  assert.equal(match([fissure("F", { est_minutes: 0 })], [relic("Axi A1", 1)])[0].estPerHour, 0);
});

test("equal rates go by the shorter mission, then by the time left", () => {
  const rows = [
    fissure("long", { est_minutes: 5 }), fissure("unknown", { expiry: null }),
    fissure("soon", { expiry: inSeconds(60) }), fissure("late", { expiry: inSeconds(600) }),
  ];
  assert.deepEqual(ids(rows, {}, []), ["late", "soon", "unknown", "long"]);
});

test("expired fissures are left out, those without an end are kept", () => {
  const rows = [
    fissure("past", { expiry: inSeconds(-60) }), fissure("now", { expiry: inSeconds(0) }),
    fissure("open", { expiry: inSeconds(1) }), fissure("unknown", { expiry: null }),
  ];
  assert.deepEqual(ids(rows), ["open", "unknown"]);
  assert.equal(match(rows, [])[0].remainingSec, 1);
});

test("storms, the Steel Path and the tier can be filtered", () => {
  const rows = [
    fissure("normal"), fissure("hard", { is_hard: true }), fissure("storm", { is_storm: true }), fissure("omnia", { tier: "Omnia" }),
  ];
  assert.deepEqual(ids(rows).sort(), ["hard", "normal", "omnia", "storm"]);
  assert.deepEqual(ids(rows, { includeStorm: false }).sort(), ["hard", "normal", "omnia"]);
  assert.deepEqual(ids(rows, { steelPath: "normal" }).sort(), ["normal", "omnia", "storm"]);
  assert.deepEqual(ids(rows, { steelPath: "sp" }), ["hard"]);
  assert.deepEqual(ids(rows, { tier: "omnia" }), ["omnia"]);
  assert.deepEqual(ids(rows, { tier: "Lith" }), []);
});

test("the mode chooses the value, and ducats rank by ducats per hour", () => {
  const plat = relic("Axi A1", 1, { radshare_ev: 80, solo_intact_ev: 11, solo_intact_ducats: 15 });
  const ducats = relic("Lith A1", 1, { radshare_ev: 4, solo_intact_ducats: 60 });
  assert.deepEqual((["radshare", "soloIntact", "ducats"] as const).map(m => relicValueForMode(plat, m)), [80, 11, 15]);
  const rows = [fissure("axi"), fissure("lith", { tier: "Lith" })];
  assert.deepEqual(ids(rows, {}, [plat, ducats]), ["axi", "lith"]);
  assert.deepEqual(match(rows, [plat, ducats], { mode: "ducats" }).map(m => [m.fissure.id, m.estPerHour]), [["lith", 1200], ["axi", 300]]);
});

test("the best fissure falls back to the first one, or to none", () => {
  assert.equal(bestFissureNow([]), null);
  assert.equal(bestFissureNow(match([fissure("F")], []))?.fissure.id, "F");
});

test("the time left is read from ISO dates only", () => {
  assert.equal(remainingSeconds(inSeconds(95), NOW + 500), 94);
  assert.equal(remainingSeconds(inSeconds(-5), NOW), -5);
  assert.equal(remainingSeconds(null, NOW), null);
  assert.equal(remainingSeconds("yakında", NOW), null);
});

test("the time left is written short", () => {
  assert.deepEqual([null, 0, -5, 59, 95, 3599, 3600, 3725].map(formatRemaining),
    ["—", "Bitti", "Bitti", "0d 59s", "1d 35s", "59d 59s", "1s 0d", "1s 2d"]);
});
