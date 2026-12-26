// What every screen needs to show a sell line the same way.
import type { SellLine } from "./types";

export * from "./format";

/** What a screen hands over to open an item's live order book. */
export type InspectedItem = { slug: string; name: string; rank?: number | null; subtype?: string | null };

/** An item name that opens the live market popup, or plain text without a handler. */
export function ItemName({ item, onInspect, className = "" }: {
  item: InspectedItem; onInspect?: (item: InspectedItem) => void; className?: string;
}) {
  if (!onInspect) return <span className={className}>{item.name}</span>;
  return (
    <button type="button" title="Canlı warframe.market emir defterini aç"
      className={`cursor-pointer border-0 bg-transparent p-0 text-left font-semibold decoration-orokin underline-offset-2 hover:text-orokin-bright hover:underline ${className}`}
      onClick={() => onInspect({ slug: item.slug, name: item.name, rank: item.rank, subtype: item.subtype })}>
      {item.name}
    </button>
  );
}

/** For a sell line or an offer; `verbose` spells out the direction. */
export function TrendBadge({ line, verbose }: {
  line: { trend?: SellLine["trend"] | null; trendPct?: number | null }; verbose?: boolean;
}) {
  if (!line.trend || line.trend === "stable" || line.trendPct == null) return null;
  const rising = line.trend === "rising";
  return (
    <span className={`orokin-badge ${rising ? "text-success" : "text-danger"}`}
      title="Son 7 günün satış fiyatı, 15–90 gün öncesine göre">
      {rising ? "↗ +" : "↘ "}{Math.round(line.trendPct)}%{verbose && (rising ? " kâr artıyor" : " düşüyor")}
    </span>
  );
}
