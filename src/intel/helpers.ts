// Pure helpers that the templates of the market guide share: no JSX, so `node --test`
// can load them. What only one template needs has a file of its own, as everything
// here is part of the guide's first chunk.
import type { CategoryShare, IntelCategory } from "./types";

// ─── Donut ────────────────────────────────────────────────────────────────────

/** A category keeps its colour whatever the metric or the window. */
export const CATEGORY_COLORS: Record<IntelCategory, string> = {
  arcane: "#338ced",
  primeSet: "#e76624",
  primePart: "#00a888",
  mod: "#d28e05",
  relic: "#e24d8b",
  riven: "#0aac23",
  other: "#6e7681",
};

export type Metric = "turnover" | "volume";

export type DonutSlice = {
  category: IntelCategory;
  label: string;
  color: string;
  value: number;
  /** Percent of the circle. */
  pct: number;
  /** Where the slice starts, in percent of the circle. */
  offset: number;
};

export function buildDonutSlices(shares: CategoryShare[], metric: Metric): DonutSlice[] {
  const found = shares.filter(s => Number.isFinite(s[metric]) && s[metric] > 0);
  const total = found.reduce((sum, s) => sum + s[metric], 0);
  let offset = 0;
  return found.map(s => {
    // Capped, so that rounding can never take the circle past 100.
    const pct = Math.min((s[metric] / total) * 100, 100 - offset);
    const slice = { category: s.category, label: s.label, color: CATEGORY_COLORS[s.category] ?? CATEGORY_COLORS.other, value: s[metric], pct, offset };
    offset += pct;
    return slice;
  });
}

// ─── Choices ──────────────────────────────────────────────────────────────────

export type WindowDays = 7 | 30;

/**
 * What a click on a period asks for. "keep": it is the chosen one already. "show": its
 * report is still on screen, so only the request for the other period has to be dropped.
 */
export function windowChange(next: WindowDays, now: {
  chosen: WindowDays;
  /** The period of the report on screen. */
  shown: number | null;
  failed: boolean;
  /** A forced refresh has not been answered: the report on screen is known to be old. */
  refreshing: boolean;
}): "keep" | "show" | "load" {
  if (next === now.chosen) return now.failed ? "load" : "keep";
  return next === now.shown && !now.refreshing ? "show" : "load";
}

/** The chosen filter, or `none` when a new report no longer has it: no option of the select would stand for it. */
export const stillOffered = <T, N>(chosen: T, offered: readonly T[], none: N): T | N =>
  offered.includes(chosen) ? chosen : none;

// ─── Text ─────────────────────────────────────────────────────────────────────

/** Shared, as `localeCompare` with options sets up a collator for every comparison. */
export const byText = new Intl.Collator("en").compare;
/** "Axi A2" before "Axi A10". */
export const byNumericText = new Intl.Collator("en", { numeric: true }).compare;

const whole = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const oneDecimal = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });
const known = (n: number | null | undefined): n is number => n != null && Number.isFinite(n);

/** "1 relic", "2 relics", "1,234 relics". */
export const counted = (n: number, noun: string) => `${whole.format(n)} ${noun}${n === 1 ? "" : "s"}`;

export const formatPlat = (n: number | null | undefined) => (known(n) ? `${whole.format(n)}p` : "—");

/** "950", "12.3K", "4.5M". */
export function formatCompact(n: number | null | undefined): string {
  if (!known(n)) return "—";
  const size = Math.abs(n);
  // From here on the thousands would round to "1,000K".
  if (size >= 999_950) return `${oneDecimal.format(n / 1_000_000)}M`;
  if (size >= 1_000) return `${oneDecimal.format(n / 1_000)}K`;
  return whole.format(n);
}

/** A drop chance, already in percent: "14.3%", "0.05%". */
export const formatChance = (pct: number | null | undefined) =>
  known(pct) ? `${Number(pct.toFixed(pct < 1 ? 2 : 1))}%` : "—";
