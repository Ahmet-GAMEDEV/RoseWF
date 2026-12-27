import assert from "node:assert/strict";
import { test } from "node:test";
import {
  effectiveEv, effectiveMinutes, effectivePlatPerHour, filterMissionFarms, summarizeMissionFarms,
  type MissionDropSummary, type MissionFarmFilter, type MissionFarmRow,
} from "./farmPlannerHelpers.ts";

const drop = (name: string, over: Partial<MissionDropSummary> = {}): MissionDropSummary =>
  ({ name, slug: null, chance: 10, value: 5, rotation: null, ...over });

const farm = (node: string, over: Partial<MissionFarmRow> = {}): MissionFarmRow => {
  const row = {
    node, game_mode: "Capture", cycle_label: "1 koşu", est_minutes: 5, ev_sealed: 10, ev_radshare: 20,
    plat_per_hour_sealed: 0, plat_per_hour_radshare: 0, top_drops: [], ...over,
  };
  // The backend's own sum.
  row.plat_per_hour_sealed = (row.ev_sealed / row.est_minutes) * 60;
  row.plat_per_hour_radshare = (row.ev_radshare / row.est_minutes) * 60;
  return row;
};

const near = (actual: number, expected: number) =>
  assert.ok(Math.abs(actual - expected) < 1e-9, `${actual} ≈ ${expected}`);

const ALL: MissionFarmFilter = { query: "", gameMode: "all", mode: "sealed", speedFactor: 1, sortBy: "platPerHour" };
const nodes = (rows: readonly MissionFarmRow[], over: Partial<MissionFarmFilter> = {}) =>
  filterMissionFarms(rows, { ...ALL, ...over }).map(r => r.node);

test("the hourly rate follows the pricing mode and the speed factor", () => {
  const row = farm("Hepit");
  assert.equal(effectiveEv(row, "sealed"), 10);
  assert.equal(effectiveEv(row, "radshare"), 20);
  near(effectivePlatPerHour(row, "sealed", 1), row.plat_per_hour_sealed);
  near(effectivePlatPerHour(row, "radshare", 1), row.plat_per_hour_radshare);
  near(effectivePlatPerHour(row, "sealed", 0.7), 120 / 0.7);
  near(effectivePlatPerHour(row, "sealed", 1.3), 120 / 1.3);
});

test("a run never takes less than a tenth of a minute", () => {
  assert.equal(effectiveMinutes(farm("A", { est_minutes: 0 }), 1), 0.1);
  near(effectiveMinutes(farm("A", { est_minutes: 10 }), 0.7), 7);
  near(effectivePlatPerHour(farm("A", { est_minutes: 0 }), "sealed", 1), 6000);
});

test("the search folds Turkish letters and covers node, mode and rewards", () => {
  const rows = [
    farm("Kappa (Sedna)", { game_mode: "Disruption", top_drops: [drop("Axi A1 Relic")] }),
    farm("Işık İstasyonu", { game_mode: "Survival" }),
    farm("Hepit (Void)", { top_drops: [drop("Blind Rage"), drop("Lith İksir")] }),
  ];
  assert.deepEqual(nodes(rows, { query: "ISIK" }), []);
  assert.deepEqual(nodes(rows, { query: "IŞIK" }), ["Işık İstasyonu"]);
  assert.deepEqual(nodes(rows, { query: " istasyonu " }), ["Işık İstasyonu"]);
  assert.deepEqual(nodes(rows, { query: "lith iksir" }), ["Hepit (Void)"]);
  assert.deepEqual(nodes(rows, { query: "BLİND" }), ["Hepit (Void)"]);
  assert.deepEqual(nodes(rows, { query: "dısruptıon" }), ["Kappa (Sedna)"]);
  assert.deepEqual(nodes(rows, { query: "yok" }), []);
});

test("the game mode has to match exactly", () => {
  const rows = [farm("A", { game_mode: "Defense" }), farm("B", { game_mode: "Mirror Defense" }), farm("C")];
  assert.deepEqual(nodes(rows, { gameMode: "Defense" }), ["A"]);
  assert.deepEqual(nodes(rows, { gameMode: "defense" }), []);
  assert.deepEqual(nodes(rows, { gameMode: "Defense", query: "b" }), []);
  assert.equal(nodes(rows).length, 3);
});

test("each sort has its own order, ties go by Turkish alphabet", () => {
  const rows = [
    farm("Uzun", { est_minutes: 20, ev_sealed: 30, ev_radshare: 200 }), // 90 and 600 per hour
    farm("Hızlı", { est_minutes: 2, ev_sealed: 5, ev_radshare: 6 }), // 150 and 180
    farm("Orta", { est_minutes: 5, ev_sealed: 10, ev_radshare: 20 }), // 120 and 240
  ];
  const before = rows.map(r => r.node);
  assert.deepEqual(nodes(rows), ["Hızlı", "Orta", "Uzun"]);
  assert.deepEqual(nodes(rows, { mode: "radshare" }), ["Uzun", "Orta", "Hızlı"]);
  assert.deepEqual(nodes(rows, { sortBy: "evPerRun" }), ["Uzun", "Orta", "Hızlı"]);
  assert.deepEqual(nodes(rows, { sortBy: "estMinutes" }), ["Hızlı", "Orta", "Uzun"]);
  assert.deepEqual(rows.map(r => r.node), before, "the input keeps its order");

  const ties = ["Zeta", "Şafak", "Sedna", "Çelik", "Ceres"].map(n => farm(n));
  for (const sortBy of ["platPerHour", "evPerRun", "estMinutes"] as const) {
    assert.deepEqual(nodes(ties, { sortBy }), ["Ceres", "Çelik", "Sedna", "Şafak", "Zeta"]);
  }
});

test("the summary names the best farm, the vault and the best quick run", () => {
  const rows = [
    farm("Kappa", { est_minutes: 10, ev_sealed: 50 }), // 300 per hour
    farm("Hepit", { est_minutes: 3, ev_sealed: 6 }), // 120 per hour, exactly on the limit
    farm("Ukko", { est_minutes: 3.1, ev_sealed: 10 }), // better, but just over it
    farm("Deimos", { game_mode: "Corrupted Vault", est_minutes: 6, ev_sealed: 9 }),
  ];
  const names = (speed: number) => {
    const s = summarizeMissionFarms(rows, "sealed", speed);
    return [s.bestHourly?.node, s.corruptedVault?.node, s.bestQuickRun?.node];
  };
  assert.deepEqual(names(1), ["Kappa", "Deimos", "Hepit"]);
  // The limit is on the player's own minutes.
  assert.deepEqual(names(0.7), ["Kappa", "Deimos", "Ukko"]);
  assert.deepEqual(names(1.3), ["Kappa", "Deimos", undefined]);
});

test("the summary follows the pricing mode and finds the vault by its node", () => {
  const rows = [
    farm("A", { ev_sealed: 10, ev_radshare: 10 }),
    farm("B", { ev_sealed: 5, ev_radshare: 50 }),
    farm("Deimos/Orokin Vault", { game_mode: "Exploration", ev_sealed: 0, ev_radshare: 0 }),
  ];
  assert.equal(summarizeMissionFarms(rows, "sealed", 1).bestHourly?.node, "A");
  assert.equal(summarizeMissionFarms(rows, "radshare", 1).bestHourly?.node, "B");
  assert.equal(summarizeMissionFarms(rows, "sealed", 1).corruptedVault?.node, "Deimos/Orokin Vault");
});

test("without an earning farm there is no best one", () => {
  const none = { bestHourly: null, corruptedVault: null, bestQuickRun: null };
  assert.deepEqual(summarizeMissionFarms([], "sealed", 1), none);
  assert.deepEqual(summarizeMissionFarms([farm("A", { est_minutes: 1, ev_sealed: 0 })], "sealed", 1), none);
});
