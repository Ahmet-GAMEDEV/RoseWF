import assert from "node:assert/strict";
import { test } from "node:test";
import {
  backupFilename, CONFIG_BACKUP_FORMAT, CONFIG_BACKUP_VERSION, exportConfigJson, LEGACY_CONFIG_BACKUP_FORMAT, MAX_BACKUP_BYTES,
  parseConfigImport,
} from "./configBackup.ts";
import type { SellerConfig } from "./types.ts";

/** Has none of the optional settings. */
const base = (over: Partial<SellerConfig> = {}): SellerConfig => ({
  maxListings: 40,
  minPrice: 5,
  minWeeklySales: 20,
  sellSingles: false,
  keepUnbuiltSets: true,
  dailyTrades: 18,
  autoStatus: true,
  resumeOnStart: false,
  cycleMinutes: 10,
  locked: [],
  risingMarginPct: 15,
  thankYouMessage: "Ty!",
  autoCopyThankYou: false,
  ducatThresholds: { low: 6, mid: 8, high: 10 },
  minimizeToTray: false,
  soundAlerts: true,
  flashTaskbar: true,
  strategy: "balanced",
  missionStatusMode: "off",
  autoCopyOffer: "off",
  autoCloseBuyOrders: true,
  autoBuy: {
    enabled: false, maxOrders: 3, maxBudget: 300, minProfit: 15, minMarginPct: 25,
    minWeeklySales: 30, maxItemPrice: 200, targets: [],
  },
  ...over,
});

/** Differs from `base` in every single setting. */
const full = () => ({
  maxListings: 77,
  minPrice: 12,
  minWeeklySales: 33,
  sellSingles: true,
  keepUnbuiltSets: false,
  dailyTrades: 0,
  autoStatus: false,
  resumeOnStart: true,
  cycleMinutes: 25,
  locked: ["flow", "serration"],
  risingMarginPct: 0,
  thankYouMessage: "Thanks {player}! 🎉",
  autoCopyThankYou: true,
  ducatThresholds: { low: 12, mid: 20, high: 35 },
  minimizeToTray: true,
  soundAlerts: false,
  flashTaskbar: false,
  strategy: "maxPlatPerTrade",
  missionStatusMode: "invisible",
  autoCopyOffer: "reply",
  autoCloseBuyOrders: false,
  autoBuy: {
    enabled: true, maxOrders: 9, maxBudget: 5000, minProfit: 40, minMarginPct: 60,
    minWeeklySales: 70, maxItemPrice: 900, targets: ["ash_prime_set"],
  },
  quietHours: { enabled: true, startHour: 23, endHour: 7, muteSounds: false, goInvisible: false },
  blockedBuyers: ["Spammer", "Jackal"],
  autoBlockLowballStrikes: 4,
  tradeReserve: { enabled: true, reserveTrades: 5, minPrice: 120 },
  dailyPlatGoal: 1500,
  invisibleAtDailyGoal: true,
}) satisfies SellerConfig;

function parsed(data: unknown, fallback: SellerConfig = base()) {
  const result = parseConfigImport(typeof data === "string" ? data : JSON.stringify(data), fallback);
  if (!result.ok) assert.fail(result.error);
  return result;
}

function rejected(text: string, error: RegExp) {
  const result = parseConfigImport(text, base());
  if (result.ok) assert.fail("should be rejected");
  assert.match(result.error, error);
}

const wrap = (config: unknown, over: object = {}) =>
  JSON.stringify({ format: CONFIG_BACKUP_FORMAT, version: CONFIG_BACKUP_VERSION, config, ...over });

test("every setting survives a round trip", () => {
  const json = exportConfigJson(full(), new Date("2026-03-04T05:06:07Z"));
  assert.deepEqual(JSON.parse(json), {
    format: "rosewf-config", version: 1, exportedAt: "2026-03-04T05:06:07.000Z", config: full(),
  });
  const { config, warnings } = parsed(json);
  assert.deepEqual(config, full());
  assert.deepEqual(warnings, []);
});

test("settings the config does not have are not invented", () => {
  assert.deepEqual(parsed(exportConfigJson(base())).config, base());
});

test("leaked secrets are never exported", () => {
  const leaky = {
    ...full(), jwt: "SECRET", token: "SECRET", password: "SECRET", email: "SECRET", cookie: "SECRET",
    autoBuy: { ...full().autoBuy, token: "SECRET" },
    tradeReserve: { ...full().tradeReserve, session: { jwt: "SECRET" } },
    quietHours: { ...full().quietHours, startHour: "SECRET" as unknown as number },
  };
  assert.doesNotMatch(exportConfigJson(leaky), /SECRET|jwt|token|password|email|cookie|session/i);
});

test("secrets are never imported, from the file or from the fallback", () => {
  const source = { ...full(), jwt: "SECRET", password: "SECRET", autoBuy: { ...full().autoBuy, email: "SECRET" } };
  const fallback = { ...base(), jwt: "SECRET" };
  const { config, warnings } = parsed(wrap(source), fallback);
  assert.deepEqual(config, full());
  // Told how many, but not which.
  assert.deepEqual(warnings, ["Ignored 3 unknown fields."]);
});

test("prototype keys are ignored", () => {
  const { config } = parsed(
    '{"minPrice":9,"__proto__":{"polluted":true},"constructor":{"x":1},"autoBuy":{"__proto__":{"polluted":true}}}',
  );
  assert.deepEqual(config, base({ minPrice: 9 }));
  assert.equal(Object.getPrototypeOf(config), Object.prototype);
  assert.equal(({} as Record<string, unknown>).polluted, undefined);
});

test("empty, oversized and broken files are refused", () => {
  rejected("", /empty/);
  rejected(" \n", /empty/);
  rejected("{ minPrice: 5", /JSON/);
  const valid = '{"minPrice":9}';
  assert.equal(parsed(valid.padEnd(MAX_BACKUP_BYTES)).config.minPrice, 9);
  rejected(valid.padEnd(MAX_BACKUP_BYTES + 1), /^The file is too large \(256 KB at most\)\.$/);
});

test("anything but an object is refused", () => {
  for (const text of ["[]", '[{"minPrice":5}]', "null", "5", '"minPrice"', "true"]) rejected(text, /settings object/);
  for (const config of [undefined, null, [], "x"]) rejected(wrap(config), /No settings found/);
});

test("a backup from before the rename is still read", () => {
  assert.equal(LEGACY_CONFIG_BACKUP_FORMAT, "frameforge-trader-config");
  const { config, warnings } = parsed(wrap(full(), { format: LEGACY_CONFIG_BACKUP_FORMAT }));
  assert.deepEqual(config, full());
  assert.deepEqual(warnings, []);
  rejected(wrap(full(), { format: LEGACY_CONFIG_BACKUP_FORMAT, version: CONFIG_BACKUP_VERSION + 1 }), /not supported/);
});

test("a foreign format or an unsupported version is refused", () => {
  rejected(wrap(full(), { format: "other-app" }), /not a RoseWF settings backup/);
  rejected(wrap(full(), { format: null }), /not a RoseWF settings backup/);
  rejected(wrap(full(), { version: CONFIG_BACKUP_VERSION + 1 }), /not supported/);
  for (const version of [undefined, null, "1", 0, 0.5]) rejected(wrap(full(), { version }), /invalid version/);
});

test("a file without a single usable setting is refused", () => {
  const none = /^No valid settings found\.$/;
  for (const config of [{}, { foo: 1 }, { minPrice: "5" }, { autoBuy: {} }]) {
    rejected(JSON.stringify(config), none);
    rejected(wrap(config), none);
  }
});

test("a partial file changes only what it names", () => {
  const fallback = full();
  const { config, warnings } = parsed({ minPrice: 99, tradeReserve: { minPrice: 60 } }, fallback);
  assert.deepEqual(config, { ...full(), minPrice: 99, tradeReserve: { enabled: true, reserveTrades: 5, minPrice: 60 } });
  assert.deepEqual(warnings, []);

  // The fallback is left alone and shares nothing with the result.
  config.locked.push("x");
  config.autoBuy.targets.push("x");
  config.ducatThresholds.low = 999;
  assert.deepEqual(fallback, full());
});

test("a partial group the fallback lacks is filled up", () => {
  const { config } = parsed({ tradeReserve: { enabled: true }, quietHours: { startHour: 1 } });
  assert.deepEqual(config.tradeReserve, { enabled: true, reserveTrades: 5, minPrice: 50 });
  assert.deepEqual(config.quietHours, { enabled: false, startHour: 1, endHour: 9, muteSounds: true, goInvisible: true });
});

// The ranges of `sanitized` in planner.rs and buyer.rs.
test("numbers are clamped to their range", () => {
  const ranges: [string, number, number][] = [
    ["maxListings", 1, 100], ["minPrice", 1, 1000], ["minWeeklySales", 0, 10000], ["dailyTrades", 0, 100],
    ["cycleMinutes", 5, 240], ["risingMarginPct", 0, 50], ["autoBlockLowballStrikes", 0, 10], ["dailyPlatGoal", 0, 50000],
    ["ducatThresholds.low", 1, 500], ["ducatThresholds.mid", 1, 500], ["ducatThresholds.high", 1, 500],
    ["autoBuy.maxOrders", 1, 10], ["autoBuy.maxBudget", 10, 100000], ["autoBuy.minProfit", 5, 500],
    ["autoBuy.minMarginPct", 10, 80], ["autoBuy.minWeeklySales", 5, 500], ["autoBuy.maxItemPrice", 10, 5000],
    ["quietHours.startHour", 0, 23], ["quietHours.endHour", 0, 23],
    ["tradeReserve.reserveTrades", 1, 20], ["tradeReserve.minPrice", 10, 5000],
  ];
  for (const [path, min, max] of ranges) {
    const keys = path.split(".");
    const read = (value: number) => {
      const { config, warnings } = parsed(keys.reduceRight<unknown>((inner, key) => ({ [key]: inner }), value));
      return [keys.reduce<any>((object, key) => object[key], config), warnings.length];
    };
    assert.deepEqual(read(min), [min, 0], path);
    assert.deepEqual(read(max), [max, 0], path);
    assert.deepEqual(read(min - 1), [min, 1], path);
    assert.deepEqual(read(max + 1), [max, 1], path);
  }
  assert.equal(parsed({ minPrice: 7.6 }).config.minPrice, 8);
});

test("values of the wrong type keep the current setting and are reported", () => {
  const { config, warnings } = parsed(
    '{"maxListings":50,"minPrice":1e999,"sellSingles":1,"strategy":"yolo","locked":"flow",'
    + '"thankYouMessage":null,"autoBuy":[],"quietHours":{"enabled":"yes"}}',
    full(),
  );
  assert.deepEqual(config, { ...full(), maxListings: 50 });
  assert.deepEqual(warnings.map(w => w.split(":")[0]).sort(),
    ["autoBuy", "locked", "minPrice", "quietHours.enabled", "sellSingles", "strategy", "thankYouMessage"]);
});

test("lists and text are cleaned and capped", () => {
  const many = (n: number) => Array.from({ length: n }, (_, i) => `i${i}`);
  const { config } = parsed({
    locked: [" flow ", "", "  ", 5, "serration"],
    blockedBuyers: [" Ali", "ali", "Veli", ""],
    thankYouMessage: "🎉".repeat(201),
  });
  assert.deepEqual(config.locked, ["flow", "serration"]);
  assert.deepEqual(config.blockedBuyers, ["Ali", "Veli"]);
  assert.equal(config.thankYouMessage, "🎉".repeat(200));

  const capped = parsed({ locked: many(2001), blockedBuyers: many(201), autoBuy: { targets: many(21) } });
  assert.deepEqual(capped.config.locked, many(2000));
  assert.deepEqual(capped.config.blockedBuyers, many(200));
  assert.deepEqual(capped.config.autoBuy.targets, many(20));
  assert.equal(capped.warnings.length, 3);
});

test("a byte order mark is accepted", () => {
  assert.equal(parsed(`\uFEFF${exportConfigJson(full())}`).config.minPrice, 12);
});

test("the file is named after the local day", () => {
  assert.equal(backupFilename(new Date(2026, 0, 5, 0, 1)), "rosewf-settings-2026-01-05.json");
  assert.equal(backupFilename(new Date(2026, 11, 31, 23, 59)), "rosewf-settings-2026-12-31.json");
  assert.match(backupFilename(), /^rosewf-settings-\d{4}-\d{2}-\d{2}\.json$/);
});
