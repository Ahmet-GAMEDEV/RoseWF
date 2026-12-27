// Pure text and sum helpers for sell lines: no JSX, so `node --test` can load them.
import type { SellLine, Strategy } from "./types";

export const STRATEGIES: Record<Strategy, { label: string; hint: string }> = {
  balanced: { label: "Balanced", hint: "Weighs price and sales speed together." },
  fastCash: {
    label: "Fast Cash",
    hint: "Best-selling items go first, priced to match the cheapest seller. Never goes below your minimum price or 60% of the real value.",
  },
  maxPlatPerTrade: { label: "Max Platinum per Trade", hint: "Expensive items go first, making the most of your daily trades." },
};

/** Text from outside as one chat line: a pasted line break would send what follows. */
export const cleanSingleLine = (text: string) =>
  text.split(/[\p{Cc}\u2028\u2029]/u).map(part => part.trim()).filter(Boolean).join(" ");

/** Asks a buyer to wait. Only ever copied; the player pastes it. */
export function busyWhisper(player: string): string {
  const name = cleanSingleLine(player);
  return name ? `/w ${name} Hi! In a mission right now, 2 min please!` : "";
}

export const KINDS: Record<SellLine["kind"], string> = {
  set: "Set", primePart: "Prime part", mod: "Mod", arcane: "Arcane", relic: "Relic", riven: "Riven", other: "Other",
};

/** "1 trade", "5 trades". */
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export const lineValue = (l: SellLine) => l.price * l.quantity;
export const totalValue = (lines: SellLine[]) => lines.reduce((sum, l) => sum + lineValue(l), 0);

/** Item slugs typed as one text, separated by commas, spaces or line breaks. */
export const parseSlugs = (text: string) => [...new Set(text.toLowerCase().split(/[\s,;]+/).filter(Boolean))];

export const signed =(platinum: number) => `${platinum > 0 ? "+" : ""}${platinum}p`;

export function detail(l: SellLine) {
  const parts = [KINDS[l.kind]];
  if (l.rank != null) parts.push(`rank ${l.rank}`);
  if (l.subtype) parts.push(l.subtype);
  return parts.join(" · ");
}

/** The chat command that invites a buyer. Only ever copied; the player pastes it. */
export function inviteWhisper(player: string) {
  return `/invite ${player.trim()}`;
}

/** The message a buyer expects, as warframe.market itself writes it. */
export function buyerWhisper(l: SellLine, buyer: { user: string; price: number }) {
  const variant = [l.rank != null ? `rank ${l.rank}` : null, l.subtype].filter(Boolean).join(", ");
  const name = variant ? `${l.name} (${variant})` : l.name;
  return `/w ${buyer.user} Hi! I want to sell: "${name}" for ${buyer.price} platinum. (warframe.market)`;
}
