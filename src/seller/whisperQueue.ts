// Pure helpers for the whisper queue: no JSX, so `node --test` can load them.
import { inviteWhisper, plural } from "./format.ts";
import type { Offer, OfferStage } from "./types";

export type OfferUrgency = "fresh" | "warn" | "stale";

const WARN_SEC = 90;
const STALE_SEC = 240;

export const OFFER_STAGE_LABEL: Record<OfferStage, string> = {
  new: "New",
  invited: "Invited",
  busy: "Asked for 2 min",
  countered: "Countered",
  done: "Done",
};

/** All offers of one buyer, so a single invite can settle them together. */
export interface BuyerGroup {
  player: string;
  /** In queue order. */
  offers: Offer[];
  /** Every offer in the group, finished ones included. */
  totalPlat: number;
  pendingCount: number;
  /** An unfinished offer worth accepting is in here. */
  hasAcceptable: boolean;
  oldestPendingAt: string | null;
  /** Wait of the oldest unfinished offer; 0 once all are done. */
  maxAgeSec: number;
  urgency: OfferUrgency;
  allDone: boolean;
  bundleInvite: string;
  /** What is still to be traded; the whole group once all are done. */
  bundleSummary: string;
}

export function offerStage(offer: Offer): OfferStage {
  return offer.stage ?? "new";
}

const isPending = (offer: Offer) => offerStage(offer) !== "done";
const isActionable = (offer: Offer) => offerStage(offer) === "new" && offer.accept;
const sumPlat = (offers: Offer[]) => offers.reduce((sum, o) => sum + o.price, 0);

/** An unreadable date counts as the newest, so it never jumps the queue. */
function offerTime(offer: Offer): number {
  const time = Date.parse(offer.at);
  return Number.isNaN(time) ? Infinity : time;
}

function oldestOffer(offers: Offer[]): Offer | null {
  let oldest: Offer | null = null;
  for (const offer of offers) {
    if (!oldest) { oldest = offer; continue; }
    const time = offerTime(offer);
    const best = offerTime(oldest);
    if (time < best || (time === best && offer.id < oldest.id)) oldest = offer;
  }
  return oldest;
}

/** Whole seconds the buyer has waited; 0 for an unreadable or future date. */
export function offerAgeSec(offer: Offer, nowMs: number): number {
  return Math.max(0, Math.floor((nowMs - offerTime(offer)) / 1000));
}

export function formatOfferAge(ageSec: number): string {
  const sec = Math.floor(ageSec);
  if (sec < 60) return `${sec}s`;
  const min = Math.floor(sec / 60);
  return min < 60 ? `${min}m` : `${Math.floor(min / 60)}h ${min % 60}m`;
}

function ageUrgency(ageSec: number): OfferUrgency {
  if (ageSec >= STALE_SEC) return "stale";
  return ageSec >= WARN_SEC ? "warn" : "fresh";
}

export function offerUrgency(offer: Offer, nowMs: number): OfferUrgency {
  return isPending(offer) ? ageUrgency(offerAgeSec(offer, nowMs)) : "fresh";
}

function buyerGroup(offers: Offer[], nowMs: number): BuyerGroup {
  const player = offers[0].from.trim();
  const pending = offers.filter(isPending);
  const oldest = oldestOffer(pending);
  const maxAgeSec = oldest ? offerAgeSec(oldest, nowMs) : 0;
  const bundle = pending.length > 0 ? pending : offers;
  const bundlePlat = sumPlat(bundle);
  const whisperOnly = bundlePlat === 0 && bundle.every(o => !o.item);
  return {
    player,
    offers,
    totalPlat: sumPlat(offers),
    pendingCount: pending.length,
    hasAcceptable: pending.some(o => o.accept),
    oldestPendingAt: oldest?.at ?? null,
    maxAgeSec,
    urgency: ageUrgency(maxAgeSec),
    allDone: pending.length === 0,
    bundleInvite: inviteWhisper(player),
    bundleSummary: whisperOnly ? plural(bundle.length, "whisper") : `${plural(bundle.length, "item")} · ${bundlePlat}p`,
  };
}

/** One group per buyer: acceptable first, then longest waiting, finished last. */
export function groupOffersByBuyer(offers: Offer[], nowMs: number): BuyerGroup[] {
  const byBuyer = new Map<string, Offer[]>();
  for (const offer of offers) {
    const key = offer.from.trim().toLowerCase();
    const known = byBuyer.get(key);
    if (known) known.push(offer);
    else byBuyer.set(key, [offer]);
  }
  return [...byBuyer.values()].map(group => buyerGroup(group, nowMs)).sort((a, b) =>
    Number(a.allDone) - Number(b.allDone)
    || Number(b.hasAcceptable) - Number(a.hasAcceptable)
    || b.maxAgeSec - a.maxAgeSec
    || b.totalPlat - a.totalPlat);
}

/** The untouched, acceptable offer that has waited longest. */
export function nextActionableOffer(offers: Offer[]): Offer | null {
  return oldestOffer(offers.filter(isActionable));
}

export function queueStats(offers: Offer[], nowMs: number) {
  const pending = offers.filter(isPending);
  return {
    pending: pending.length,
    acceptable: pending.filter(isActionable).length,
    invited: pending.filter(o => offerStage(o) === "invited").length,
    stale: pending.filter(o => offerUrgency(o, nowMs) === "stale").length,
    pendingPlat: sumPlat(pending.filter(o => o.accept)),
  };
}
