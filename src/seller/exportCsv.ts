// Sales and the plan as CSV files a spreadsheet opens as they are.
import { detail, KINDS, lineValue } from "./format.ts";
import type { Plan, Sale, SellLine } from "./types";

/** Tells Excel the file is UTF-8, or non-ASCII letters come out garbled. */
const BOM = "\uFEFF";

/**
 * A number is written as it is, so a negative one stays a number. Text that a
 * spreadsheet would run as a formula (player names are not ours to trust) gets
 * a leading apostrophe, and is quoted as RFC 4180 asks.
 */
function cell(value: string | number): string {
  if (typeof value === "number") return String(value);
  const safe = /^[=+\-@\t\r]/.test(value) ? `'${value}` : value;
  return /[",\r\n]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
}

const csv = (rows: (string | number)[][]) => BOM + rows.map(row => `${row.map(cell).join(",")}\r\n`).join("");

/** `YYYY-MM-DD HH:MM:SS` in UTC; anything unreadable is kept as it came. */
function utc(iso: string) {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : date.toISOString().slice(0, 19).replace("T", " ");
}

const saleKind = (platinum: number) => (platinum > 0 ? "Sale" : platinum < 0 ? "Purchase" : "Trade");

export function salesToCsv(sales: Sale[]): string {
  return csv([
    ["Date (UTC)", "Type", "Player", "Items", "Net Platinum"],
    ...sales.map(s => [utc(s.at), saleKind(s.platinum), s.player, s.items.join("; "), s.platinum]),
  ]);
}

/** Rank and refinement tell apart lines that share a name. */
function lineName(l: SellLine) {
  const variant = detail(l).split(" · ").slice(1).join(", ");
  return variant ? `${l.name} (${variant})` : l.name;
}

export function planToCsv(plan: Plan): string {
  const rows = (status: string, lines: SellLine[]) => lines.map(l =>
    [status, lineName(l), KINDS[l.kind], l.quantity, l.price, lineValue(l), Math.round(l.weekly), Math.round(l.trendPct)]);
  return csv([
    ["Status", "Name", "Type", "Quantity", "Price (p)", "Total (p)", "Weekly Volume", "Trend (%)"],
    ...rows("For sale", plan.sell),
    ...rows("Queued", plan.waiting),
  ]);
}

/** Hands the text to the webview's download, without a dialog plugin. */
export function downloadText(filename: string, content: string, type: string): void {
  const url = URL.createObjectURL(new Blob([content], { type: `${type};charset=utf-8` }));
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.append(link);
  link.click();
  link.remove();
  // Not at once: the webview may still be reading it.
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export const downloadCsv = (filename: string, content: string) => downloadText(filename, content, "text/csv");
