// Pure helpers for the price watchlist: no JSX, so `node --test` can load them.

/** What the player wants to do: "buy" watches sellers, "sell" watches buyers. */
export type WatchSide = "buy" | "sell";

export interface WatchItem {
  id: number;
  slug: string;
  name: string;
  side: WatchSide;
  targetPrice: number;
  rank: number | null;
  subtype: string | null;
  ingameOnly: boolean;
  enabled: boolean;
  /** Per unit, whether or not it met the target. */
  lastBestPrice: number | null;
  lastBestUser: string | null;
  lastWhisper: string | null;
  lastCheckedAt: string | null;
  lastAlertedAt: string | null;
  lastAlertedPrice: number | null;
}

export interface WatchAlert {
  watchId: number;
  slug: string;
  name: string;
  side: WatchSide;
  targetPrice: number;
  matchedPrice: number;
  player: string;
  status: string;
  rank: number | null;
  subtype: string | null;
  whisper: string;
  at: string;
}

export const MAX_WATCH_ITEMS = 20;

export const SIDE_LABEL: Record<WatchSide, string> = { buy: "Ucuz satıcı ≤", sell: "Yüksek alıcı ≥" };

/** A first target: 10% under the cheapest seller, or 10% over the best buyer. */
export function suggestedTargetPrice(side: WatchSide, bestSell?: number | null, bestBuy?: number | null): number {
  const best = side === "buy" ? bestSell : bestBuy;
  if (!best) return 10;
  // Multiplied before dividing: 100 * 1.1 rounds up to 111.
  return side === "buy" ? Math.max(1, Math.floor((best * 9) / 10)) : Math.ceil((best * 11) / 10);
}

export interface WatchGap {
  met: boolean;
  /** Platinum the price still has to move; 0 when met, null without a price. */
  gap: number | null;
  label: string;
}

export function watchGap(item: Pick<WatchItem, "side" | "targetPrice" | "enabled" | "lastBestPrice" | "lastCheckedAt">): WatchGap {
  const price = item.lastBestPrice;
  const distance = price == null ? null : item.side === "buy" ? price - item.targetPrice : item.targetPrice - price;
  const met = distance != null && distance <= 0;
  const gap = distance == null ? null : Math.max(0, distance);
  const label = !item.enabled ? "Duraklatıldı"
    : item.lastCheckedAt == null ? "Kontrol bekliyor"
    : gap == null ? "Uygun emir yok"
    : met ? "Hedef tuttu"
    : `Hedefe ${gap}p kaldı`;
  return { met, gap, label };
}

/** How long ago a check ran. */
export function agoLabel(iso: string | null, now = Date.now()): string {
  if (!iso) return "henüz kontrol edilmedi";
  const minutes = Math.floor((now - Date.parse(iso)) / 60_000);
  if (minutes < 1) return "az önce";
  return minutes < 60 ? `${minutes} dk önce` : `${Math.floor(minutes / 60)} sa önce`;
}

/** A typed price as whole platinum, or null when it is not one. */
export function parsePrice(text: string): number | null {
  const price = Number(text);
  return Number.isInteger(price) && price >= 1 && price <= 0xffff_ffff ? price : null;
}
