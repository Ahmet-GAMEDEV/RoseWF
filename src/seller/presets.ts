// One-click trade profiles and quiet hours. JSX-free so `node --test` can run it.

import type { SellerConfig } from "./types";

export type PresetId = "fastCash" | "balanced" | "maxPlat" | "baroWeekend";

type PresetFields = Pick<SellerConfig, "strategy" | "minPrice" | "risingMarginPct" | "maxListings" | "ducatThresholds">;

export interface TradePreset {
  id: PresetId;
  label: string;
  shortLabel: string;
  description: string;
  patch: Partial<PresetFields>;
}

export const TRADE_PRESETS: readonly TradePreset[] = [
  {
    id: "fastCash",
    label: "⚡ Fast Cash",
    shortLabel: "Fast Cash",
    description: "Fastest-moving items, aggressive listing",
    patch: { strategy: "fastCash", minPrice: 10, risingMarginPct: 0, maxListings: 30 },
  },
  {
    id: "balanced",
    label: "⚖️ Balanced",
    shortLabel: "Balanced",
    description: "A balance of price and speed",
    patch: { strategy: "balanced", minPrice: 15, risingMarginPct: 10, maxListings: 25 },
  },
  {
    id: "maxPlat",
    label: "💎 Patient Profit",
    shortLabel: "Patient",
    description: "More platinum per trade, higher margin on rising items",
    patch: { strategy: "maxPlatPerTrade", minPrice: 25, risingMarginPct: 20, maxListings: 20 },
  },
  {
    id: "baroWeekend",
    label: "🏛️ Baro Weekend",
    shortLabel: "Baro",
    description: "Keeps high-ducat Prime parts for Baro Ki'Teer",
    patch: { strategy: "balanced", ducatThresholds: { low: 12, mid: 20, high: 35 } },
  },
];

/** A copy of `config` with only the preset's own fields replaced. */
export function applyPreset<T extends PresetFields>(config: T, presetId: PresetId): T {
  const preset = TRADE_PRESETS.find(p => p.id === presetId);
  if (!preset) return { ...config };
  const { patch } = preset;
  return {
    ...config,
    ...patch,
    ducatThresholds: { ...(patch.ducatThresholds ?? config.ducatThresholds) },
  };
}

function matches(config: PresetFields, { patch }: TradePreset): boolean {
  const ducats = patch.ducatThresholds;
  return (patch.strategy === undefined || config.strategy === patch.strategy)
    && (patch.minPrice === undefined || config.minPrice === patch.minPrice)
    && (patch.risingMarginPct === undefined || config.risingMarginPct === patch.risingMarginPct)
    && (patch.maxListings === undefined || config.maxListings === patch.maxListings)
    && (ducats === undefined
      || (config.ducatThresholds.low === ducats.low
        && config.ducatThresholds.mid === ducats.mid
        && config.ducatThresholds.high === ducats.high));
}

/**
 * The preset the config currently equals. Presets that pin the ducat thresholds
 * are checked first: "balanced" ignores them, so it would hide "baroWeekend".
 */
export function detectActivePreset(config: PresetFields): PresetId | "custom" {
  const active = TRADE_PRESETS.find(p => p.patch.ducatThresholds && matches(config, p))
    ?? TRADE_PRESETS.find(p => matches(config, p));
  return active?.id ?? "custom";
}

export interface QuietHours {
  enabled: boolean;
  startHour: number;
  endHour: number;
  muteSounds: boolean;
  goInvisible: boolean;
}

/** Whether `hour` (0-23) is quiet. The end hour is exclusive; ranges may cross midnight. */
export function isQuietHour(hour: number, q: QuietHours): boolean {
  if (!q.enabled || q.startHour === q.endHour) return false;
  return q.startHour < q.endHour
    ? hour >= q.startHour && hour < q.endHour
    : hour >= q.startHour || hour < q.endHour;
}

const clock = (hour: number) => `${String(hour).padStart(2, "0")}:00`;

/** For example "02:00 – 09:00". */
export function formatQuietRange(q: QuietHours): string {
  return `${clock(q.startHour)} – ${clock(q.endHour)}`;
}
