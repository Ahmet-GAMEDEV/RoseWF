import assert from "node:assert/strict";
import { test } from "node:test";
import {
  ADVERSARY_ELEMENTS, filterVarziaRelics, formatDaysLeft, KUVA_WEAPONS, lichWhisper, summarizeVarzia, TENET_WEAPONS, varziaTime,
  type VarziaRelicRow, type VarziaSort,
} from "./resurgenceHelpers.ts";

const relic = (name: string, over: Partial<VarziaRelicRow> = {}): VarziaRelicRow => ({
  name, slug: `${name.toLowerCase().replace(/ /g, "_")}_relic`, aya_cost: 1,
  solo_intact_ev: 5, radshare_ev: 10, sealed_intact_price: null,
  plat_per_aya_radshare: 10, plat_per_aya_sealed: null,
  top_reward: null, top_reward_slug: null, top_reward_price: null, owned_total: 0, ...over,
});

const ROWS = [
  relic("Axi A10"),
  relic("Lith G1", { plat_per_aya_radshare: 30, radshare_ev: 30, plat_per_aya_sealed: 4, owned_total: 2 }),
  relic("Axi A2", { radshare_ev: 40, plat_per_aya_sealed: 9, top_reward: "Nikana Prime Blade", top_reward_price: 60 }),
  relic("Neo I1", { plat_per_aya_radshare: 20, top_reward: "Ivara Prime Chassis", top_reward_price: 80, owned_total: 5 }),
];

test("varzia relics sort highest first, missing values last and ties by name", () => {
  const order = (sortBy: VarziaSort) => filterVarziaRelics(ROWS, { query: "", sortBy }).map(r => r.name);
  assert.deepEqual(order("radshareAya"), ["Lith G1", "Neo I1", "Axi A2", "Axi A10"]);
  assert.deepEqual(order("sealedAya"), ["Axi A2", "Lith G1", "Axi A10", "Neo I1"]);
  assert.deepEqual(order("radshareEv"), ["Axi A2", "Lith G1", "Axi A10", "Neo I1"]);
  assert.deepEqual(order("topReward"), ["Neo I1", "Axi A2", "Axi A10", "Lith G1"]);
  assert.deepEqual(order("owned"), ["Neo I1", "Lith G1", "Axi A2", "Axi A10"]);
  assert.equal(ROWS[0].name, "Axi A10", "the input keeps its order");
});

test("varzia search folds Turkish letters and matches the relic or its best reward", () => {
  const find = (query: string) => filterVarziaRelics(ROWS, { query, sortBy: "radshareAya" }).map(r => r.name);
  assert.deepEqual(find("  LİTH "), ["Lith G1"]);
  assert.deepEqual(find("ıvara"), ["Neo I1"]);
  assert.deepEqual(find("NIKANA"), ["Axi A2"]);
  assert.deepEqual(find("yok"), []);
});

test("the varzia summary picks the best relic per Aya and counts the owned ones", () => {
  const sum = summarizeVarzia(ROWS);
  assert.equal(sum.bestRadshare?.name, "Lith G1");
  assert.equal(sum.bestSealed?.name, "Axi A2");
  assert.equal(sum.totalOwned, 7);

  assert.deepEqual(summarizeVarzia([]), { bestRadshare: null, bestSealed: null, totalOwned: 0 });
  // Without prices there is no best one.
  const unpriced = summarizeVarzia([relic("Axi A1", { plat_per_aya_radshare: 0, owned_total: 1 })]);
  assert.deepEqual(unpriced, { bestRadshare: null, bestSealed: null, totalOwned: 1 });
});

test("a lich whisper names the weapon, the bonus and the ephemera", () => {
  const row = {
    seller: "Tenno", weapon_name: "Kuva Nukor", element: "toxin", damage: 60, has_ephemera: true, buyout_price: 250,
  };
  assert.equal(lichWhisper(row),
    "/w Tenno Hi! I want to buy your Kuva Nukor (Toxin 60% + Ephemera) for 250p. (warframe.market)");
  assert.equal(lichWhisper({ ...row, element: "heat", damage: 52.5, has_ephemera: false }),
    "/w Tenno Hi! I want to buy your Kuva Nukor (Heat 52.5%) for 250p. (warframe.market)");
});

test("a lich whisper stays one line and needs a seller", () => {
  const row = {
    seller: "Ten\nno", weapon_name: "Kuva\r\nHek", element: "void", damage: 30, has_ephemera: false, buyout_price: 10,
  };
  assert.equal(lichWhisper(row), "/w Ten no Hi! I want to buy your Kuva Hek (Void 30%) for 10p. (warframe.market)");
  assert.equal(lichWhisper({ ...row, seller: " \n" }), "");
});

test("the time left is in days and hours, rounded down", () => {
  assert.equal(formatDaysLeft(4.5), "4 gün 12 sa");
  assert.equal(formatDaysLeft(3), "3 gün");
  assert.equal(formatDaysLeft(1.99), "1 gün 23 sa");
  assert.equal(formatDaysLeft(0.5), "12 sa");
  assert.equal(formatDaysLeft(0.01), "< 1 sa");
  for (let h = 1; h < 24; h++) assert.equal(formatDaysLeft(3 + h / 24), `3 gün ${h} sa`);
  for (const none of [null, 0, -2, NaN]) assert.equal(formatDaysLeft(none), "—");
});

test("the time left of the rotation follows the clock, not the report", () => {
  const day = 86_400_000;
  const end = Date.parse("2026-01-31T18:00:00Z");
  // Made nine days before the end.
  const report = { active: true, expiry: "2026-01-31T18:00:00Z", days_left: 9, ending_soon: false };
  assert.deepEqual(varziaTime(report, end - 9 * day), { active: true, daysLeft: 9, endingSoon: false });
  assert.deepEqual(varziaTime(report, end - 7 * day), { active: true, daysLeft: 7, endingSoon: true });
  assert.deepEqual(varziaTime(report, end), { active: false, daysLeft: 0, endingSoon: false });
  assert.equal(varziaTime(report, end + day).active, false);
  assert.equal(varziaTime({ ...report, active: false }, end - day).active, false);
  // Without a readable end the report is all there is.
  for (const expiry of [null, "yakında"])
    assert.deepEqual(varziaTime({ ...report, expiry }, end + day), { active: true, daysLeft: 9, endingSoon: false });
});

test("the element and weapon lists have no duplicates", () => {
  assert.equal(new Set(ADVERSARY_ELEMENTS.map(e => e.id)).size, 7);
  for (const [list, prefix, size] of [[KUVA_WEAPONS, "kuva_", 20], [TENET_WEAPONS, "tenet_", 10]] as const) {
    assert.equal(new Set(list.map(w => w.slug)).size, size);
    assert.ok(list.every(w => w.slug.startsWith(prefix)));
    // warframe.market's url names are the weapon's name in lower case.
    for (const w of list) assert.equal(w.slug, w.name.toLowerCase().replaceAll(" ", "_"));
  }
});
