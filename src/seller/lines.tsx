// What every screen needs to show a sell line the same way.
import type { SellLine } from "./types";

export const KINDS: Record<SellLine["kind"], string> = {
  set: "Set", primePart: "Prime parça", mod: "Mod", arcane: "Arcane", relic: "Relic", riven: "Riven", other: "Diğer",
};

export const lineValue = (l: SellLine) => l.price * l.quantity;
export const totalValue = (lines: SellLine[]) => lines.reduce((sum, l) => sum + lineValue(l), 0);

export const signed = (platinum: number) => `${platinum > 0 ? "+" : ""}${platinum}p`;

export function detail(l: SellLine) {
  const parts = [KINDS[l.kind]];
  if (l.rank != null) parts.push(`seviye ${l.rank}`);
  if (l.subtype) parts.push(l.subtype);
  return parts.join(" · ");
}

/** The message a buyer expects, as warframe.market itself writes it. */
export function buyerWhisper(l: SellLine, buyer: { user: string; price: number }) {
  const variant = [l.rank != null ? `rank ${l.rank}` : null, l.subtype].filter(Boolean).join(", ");
  const name = variant ? `${l.name} (${variant})` : l.name;
  return `/w ${buyer.user} Hi! I want to sell: "${name}" for ${buyer.price} platinum. (warframe.market)`;
}

export function TrendBadge({ line }: { line: SellLine }) {
  if (line.trend === "stable") return null;
  const rising = line.trend === "rising";
  return (
    <span className={`orokin-badge ${rising ? "text-success" : "text-danger"}`}
      title="Son 7 günün satış fiyatı, 15–90 gün öncesine göre">
      {rising ? "↗ +" : "↘ "}{Math.round(line.trendPct)}%
    </span>
  );
}
