import assert from "node:assert/strict";
import { test } from "node:test";
import {
  applyPreset, detectActivePreset, formatQuietRange, isQuietHour, TRADE_PRESETS, type QuietHours,
} from "./presets.ts";
import type { SellerConfig } from "./types.ts";

const config = (over: Partial<SellerConfig> = {}): SellerConfig => ({
  maxListings: 40,
  minPrice: 5,
  minWeeklySales: 10,
  sellSingles: true,
  keepUnbuiltSets: true,
  dailyTrades: 8,
  autoStatus: true,
  resumeOnStart: false,
  cycleMinutes: 10,
  locked: ["flow", "serration"],
  risingMarginPct: 15,
  thankYouMessage: "Teşekkürler!",
  autoCopyThankYou: true,
  ducatThresholds: { low: 6, mid: 8, high: 10 },
  minimizeToTray: true,
  soundAlerts: true,
  flashTaskbar: false,
  strategy: "balanced",
  missionStatusMode: "off",
  autoCopyOffer: "off",
  autoCloseBuyOrders: false,
  ...over,
});

const quiet = (startHour: number, endHour: number, enabled = true): QuietHours =>
  ({ enabled, startHour, endHour, muteSounds: true, goInvisible: false });

test("a preset changes only its own fields and never the input", () => {
  for (const preset of TRADE_PRESETS) {
    // Fields this module knows nothing about have to survive as well.
    const before = { ...config(), blockedBuyers: ["Spammer"], quietHours: quiet(23, 7) };
    const copy = structuredClone(before);
    const after = applyPreset(before, preset.id);
    assert.deepEqual(after, { ...copy, ...preset.patch }, preset.id);
    assert.deepEqual(before, copy, preset.id);
    assert.notEqual(after, before);
  }
});

test("applied ducat thresholds are a fresh copy", () => {
  const before = config();
  const baro = applyPreset(before, "baroWeekend");
  baro.ducatThresholds.low = 99;
  assert.deepEqual(applyPreset(before, "baroWeekend").ducatThresholds, { low: 12, mid: 20, high: 35 });

  const fast = applyPreset(before, "fastCash");
  fast.ducatThresholds.low = 99;
  assert.equal(before.ducatThresholds.low, 6);
});

test("every applied preset is detected", () => {
  for (const { id } of TRADE_PRESETS) assert.equal(detectActivePreset(applyPreset(config(), id)), id);
});

test("baro wins over balanced when the config matches both", () => {
  const balanced = applyPreset(config(), "balanced");
  assert.equal(detectActivePreset(balanced), "balanced");
  assert.equal(detectActivePreset(applyPreset(balanced, "baroWeekend")), "baroWeekend");
});

test("a hand-edited config is custom", () => {
  assert.equal(detectActivePreset(config()), "custom");
  for (const id of ["fastCash", "balanced", "maxPlat"] as const) {
    const applied = applyPreset(config(), id);
    assert.equal(detectActivePreset({ ...applied, minPrice: applied.minPrice + 1 }), "custom", id);
    assert.equal(detectActivePreset({ ...applied, risingMarginPct: applied.risingMarginPct + 1 }), "custom", id);
    assert.equal(detectActivePreset({ ...applied, maxListings: applied.maxListings + 1 }), "custom", id);
  }
  const fast = applyPreset(config(), "fastCash");
  assert.equal(detectActivePreset({ ...fast, strategy: "maxPlatPerTrade" }), "custom");

  const baro = applyPreset(config(), "baroWeekend");
  assert.equal(detectActivePreset({ ...baro, strategy: "fastCash" }), "custom");
  for (const band of ["low", "mid", "high"] as const) {
    const ducatThresholds = { ...baro.ducatThresholds, [band]: baro.ducatThresholds[band] + 1 };
    assert.equal(detectActivePreset({ ...baro, ducatThresholds }), "custom", band);
  }
});

test("quiet hours within a day exclude the end hour", () => {
  const q = quiet(14, 18);
  assert.deepEqual([13, 14, 17, 18].map(h => isQuietHour(h, q)), [false, true, true, false]);
});

test("quiet hours can cross midnight", () => {
  const q = quiet(23, 7);
  assert.deepEqual([22, 23, 0, 6, 7].map(h => isQuietHour(h, q)), [false, true, true, true, false]);
});

test("an empty or disabled range is never quiet", () => {
  for (let hour = 0; hour < 24; hour++) {
    assert.equal(isQuietHour(hour, quiet(5, 5)), false);
    assert.equal(isQuietHour(hour, quiet(23, 7, false)), false);
  }
});

test("quiet ranges are shown as padded clock times", () => {
  assert.equal(formatQuietRange(quiet(2, 9)), "02:00 – 09:00");
  assert.equal(formatQuietRange(quiet(23, 0)), "23:00 – 00:00");
});
