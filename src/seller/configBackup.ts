// Settings as a JSON file, and back. Both directions go through one whitelist,
// so nothing outside `SellerConfig` is ever written out or taken in.
import { plural } from "./format.ts";
import type { SellerConfig, TradeReserve } from "./types";

export const CONFIG_BACKUP_FORMAT = "rosewf-config";
/** From before the app was renamed; such files are still read, never written. */
export const LEGACY_CONFIG_BACKUP_FORMAT = "frameforge-trader-config";
export const CONFIG_BACKUP_VERSION = 1;
export const MAX_BACKUP_BYTES = 256 * 1024;

export interface ConfigBackupFile {
  format: typeof CONFIG_BACKUP_FORMAT;
  version: number;
  exportedAt: string;
  config: SellerConfig;
}

export type ParseConfigResult =
  | { ok: true; config: SellerConfig; warnings: string[] }
  | { ok: false; error: string };

type IntField = { kind: "int"; min: number; max: number };
type BoolField = { kind: "bool" };
type EnumField<T = string> = { kind: "enum"; values: readonly T[] };
type TextField = { kind: "text"; maxChars: number };
/** `unique` ignores case, as the backend does for player names. */
type ListField = { kind: "list"; maxItems: number; unique?: boolean };
/** `defaults` fills up a partial group the current settings do not have yet. */
type GroupField<T> = { kind: "group"; fields: Schema<T>; defaults?: T };

type FieldFor<T> =
  [T] extends [number] ? IntField
  : [T] extends [boolean] ? BoolField
  : [T] extends [string] ? (string extends T ? TextField : EnumField<T>)
  : [T] extends [string[]] ? ListField
  : GroupField<T>;

/** Every key is required: a setting added to the type cannot be forgotten here. */
type Schema<T> = { [K in keyof T]-?: FieldFor<NonNullable<T[K]>> };

type ValueField = IntField | BoolField | EnumField | TextField | ListField;
type Field = ValueField | { kind: "group"; fields: Fields; defaults?: object };
type Fields = { [key: string]: Field };
type Json = Record<string, unknown>;

/** Same as `TradeReserve::default` in planner.rs. */
export const DEFAULT_TRADE_RESERVE: TradeReserve = { enabled: false, reserveTrades: 5, minPrice: 50 };

const int = (min: number, max: number): IntField => ({ kind: "int", min, max });
const bool: BoolField = { kind: "bool" };

/** Ranges are those of `sanitized` in planner.rs and buyer.rs, which has the last word. */
const SCHEMA: Schema<SellerConfig> = {
  maxListings: int(1, 100),
  minPrice: int(1, 1000),
  minWeeklySales: int(0, 10_000),
  sellSingles: bool,
  keepUnbuiltSets: bool,
  dailyTrades: int(0, 100),
  autoStatus: bool,
  resumeOnStart: bool,
  cycleMinutes: int(5, 240),
  // The backend has no limit here; this one only stops absurd files.
  locked: { kind: "list", maxItems: 2000 },
  risingMarginPct: int(0, 50),
  thankYouMessage: { kind: "text", maxChars: 200 },
  autoCopyThankYou: bool,
  ducatThresholds: {
    kind: "group",
    fields: { low: int(1, 500), mid: int(1, 500), high: int(1, 500) },
  },
  minimizeToTray: bool,
  soundAlerts: bool,
  flashTaskbar: bool,
  strategy: { kind: "enum", values: ["balanced", "fastCash", "maxPlatPerTrade"] },
  missionStatusMode: { kind: "enum", values: ["off", "online", "invisible"] },
  autoCopyOffer: { kind: "enum", values: ["off", "invite", "reply"] },
  autoCloseBuyOrders: bool,
  autoBuy: {
    kind: "group",
    fields: {
      enabled: bool,
      maxOrders: int(1, 10),
      maxBudget: int(10, 100_000),
      minProfit: int(5, 500),
      minMarginPct: int(10, 80),
      minWeeklySales: int(5, 500),
      maxItemPrice: int(10, 5000),
      targets: { kind: "list", maxItems: 20 },
    },
  },
  quietHours: {
    kind: "group",
    fields: { enabled: bool, startHour: int(0, 23), endHour: int(0, 23), muteSounds: bool, goInvisible: bool },
    // Same as `QuietHours::default` in planner.rs.
    defaults: { enabled: false, startHour: 2, endHour: 9, muteSounds: true, goInvisible: true },
  },
  blockedBuyers: { kind: "list", maxItems: 200, unique: true },
  autoBlockLowballStrikes: int(0, 10),
  tradeReserve: {
    kind: "group",
    fields: { enabled: bool, reserveTrades: int(1, 20), minPrice: int(10, 5000) },
    defaults: DEFAULT_TRADE_RESERVE,
  },
  dailyPlatGoal: int(0, 50_000),
  invisibleAtDailyGoal: bool,
};

/** The same table without its per-key types, for walking over it. */
const FIELDS = SCHEMA as unknown as Fields;

const isObject = (value: unknown): value is Json =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Own keys only: `constructor` and the like must not be found on the prototype. */
const has = (object: object, key: string) => Object.prototype.hasOwnProperty.call(object, key);

/** Known settings of the right type, as fresh copies with their values untouched. */
function pick(source: unknown, fields: Fields): Json {
  const out: Json = {};
  if (!isObject(source)) return out;
  for (const [key, field] of Object.entries(fields)) {
    if (!has(source, key)) continue;
    const value = source[key];
    switch (field.kind) {
      case "int": if (Number.isFinite(value)) out[key] = value; break;
      case "bool": if (typeof value === "boolean") out[key] = value; break;
      case "enum": if (field.values.includes(value as string)) out[key] = value; break;
      case "text": if (typeof value === "string") out[key] = value; break;
      case "list": if (Array.isArray(value)) out[key] = value.filter(v => typeof v === "string"); break;
      case "group": if (isObject(value)) out[key] = pick(value, field.fields); break;
    }
  }
  return out;
}

interface Report { warnings: string[]; unknown: number }

function readList(value: unknown[], field: ListField, path: string, report: Report): string[] {
  const texts = value.filter((v): v is string => typeof v === "string");
  if (texts.length < value.length) {
    report.warnings.push(`${path}: skipped ${plural(value.length - texts.length, "non-text entry", "non-text entries")}.`);
  }
  const seen = new Set<string>();
  const items = texts.map(text => text.trim()).filter(text => {
    if (!text) return false;
    if (!field.unique) return true;
    const key = text.toLowerCase();
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
  if (items.length > field.maxItems) {
    report.warnings.push(`${path}: only the first ${field.maxItems} entries were kept.`);
  }
  return items.slice(0, field.maxItems);
}

/** The value brought into its range, or undefined when it is not usable at all. */
function readValue(value: unknown, field: ValueField, path: string, report: Report): unknown {
  switch (field.kind) {
    case "int": {
      if (typeof value !== "number" || !Number.isFinite(value)) return undefined;
      // The backend reads integers and refuses the whole config over a fraction.
      const fixed = Math.min(field.max, Math.max(field.min, Math.round(value)));
      if (fixed !== value) report.warnings.push(`${path}: value adjusted to ${fixed}.`);
      return fixed;
    }
    case "bool": return typeof value === "boolean" ? value : undefined;
    case "enum": return field.values.includes(value as string) ? value : undefined;
    case "text": {
      if (typeof value !== "string") return undefined;
      // By code point, so an emoji is not cut in half.
      const chars = [...value];
      if (chars.length <= field.maxChars) return value;
      report.warnings.push(`${path}: shortened to the first ${field.maxChars} characters.`);
      return chars.slice(0, field.maxChars).join("");
    }
    case "list": return Array.isArray(value) ? readList(value, field, path, report) : undefined;
  }
}

/** Writes the usable settings of `source` over `target`; returns how many there were. */
function merge(target: Json, source: Json, fields: Fields, prefix: string, report: Report): number {
  let recognized = 0;
  report.unknown += Object.keys(source).filter(key => !has(fields, key)).length;
  for (const [key, field] of Object.entries(fields)) {
    if (!has(source, key)) continue;
    const value = source[key];
    const path = prefix + key;
    if (field.kind === "group" && isObject(value)) {
      const group: Json = { ...field.defaults, ...(target[key] as Json | undefined) };
      const count = merge(group, value, field.fields, `${path}.`, report);
      if (count > 0) target[key] = group;
      recognized += count;
      continue;
    }
    const read = field.kind === "group" ? undefined : readValue(value, field, path, report);
    if (read === undefined) {
      report.warnings.push(`${path}: invalid value, kept the current setting.`);
      continue;
    }
    target[key] = read;
    recognized++;
  }
  return recognized;
}

export function exportConfigJson(config: SellerConfig, now: Date = new Date()): string {
  const file: ConfigBackupFile = {
    format: CONFIG_BACKUP_FORMAT,
    version: CONFIG_BACKUP_VERSION,
    exportedAt: now.toISOString(),
    config: pick(config, FIELDS) as unknown as SellerConfig,
  };
  return JSON.stringify(file, null, 2);
}

const fail = (error: string): ParseConfigResult => ({ ok: false, error });

/** Settings of a backup file (or a bare config object) over a copy of `fallback`. */
export function parseConfigImport(text: string, fallback: SellerConfig): ParseConfigResult {
  if (text.length > MAX_BACKUP_BYTES) return fail("The file is too large (256 KB at most).");
  // Also drops the byte order mark some editors put in front.
  const trimmed = text.trim();
  if (!trimmed) return fail("The file is empty.");

  let data: unknown;
  try {
    data = JSON.parse(trimmed);
  } catch {
    return fail("The file is not valid JSON.");
  }
  if (!isObject(data)) return fail("The file does not contain a settings object.");

  let source: unknown = data;
  if (has(data, "format")) {
    if (data.format !== CONFIG_BACKUP_FORMAT && data.format !== LEGACY_CONFIG_BACKUP_FORMAT) {
      return fail("This file is not a RoseWF settings backup.");
    }
    const version = data.version;
    if (typeof version !== "number" || !Number.isInteger(version) || version < 1) {
      return fail("The backup file has an invalid version.");
    }
    if (version > CONFIG_BACKUP_VERSION) {
      return fail(`Backup file version ${version} is not supported; please update the app.`);
    }
    source = data.config;
  }
  if (!isObject(source)) return fail("No settings found in the backup file.");

  const config = pick(fallback, FIELDS);
  const report: Report = { warnings: [], unknown: 0 };
  if (merge(config, source, FIELDS, "", report) === 0) return fail("No valid settings found.");
  // Counted, not named: the name itself may be something private.
  if (report.unknown > 0) report.warnings.push(`Ignored ${plural(report.unknown, "unknown field")}.`);
  return { ok: true, config: config as unknown as SellerConfig, warnings: report.warnings };
}

/** Dated by the user's own calendar day, not the UTC one. */
export function backupFilename(now: Date = new Date()): string {
  const pad = (n: number, width = 2) => String(n).padStart(width, "0");
  return `rosewf-settings-${pad(now.getFullYear(), 4)}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}.json`;
}
