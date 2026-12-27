import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "../constants/tauri";
import { useWindowActive } from "../shared/useWindowActive";
import { busyWhisper, inviteWhisper, signed, TrendBadge, type InspectedItem } from "./lines";
import { playOfferSound, playSaleSound, playWatchlistSound } from "./sound";
import { BTN, CopyButton } from "./tableTools";
import type { Offer, TradeCompleted } from "./types";
import type { WatchAlert } from "./watchlistLogic";

const CLOSE_MS = 18_000;
/** Older cards give way; offers stay listed on the seller page anyway. */
const MAX_CARDS = 4;
const AUTO_COPIED = { invite: "✓ /invite copied", reply: "✓ Reply copied", busy: "✓ 2 min copied" };

type NewCard = { offer: Offer } | { trade: TradeCompleted } | { alert: WatchAlert };
type Card = { id: number } & NewCard;

function Toast({ tone, title, onClose, children }: {
  tone: string; title: ReactNode; onClose: () => void; children: ReactNode;
}) {
  // A card must not be gone before the player is back from the game.
  const windowActive = useWindowActive();
  const [hovered, setHovered] = useState(false);
  const [inUse, setInUse] = useState(false);
  const paused = !windowActive || hovered || inUse;
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (paused) return;
    const timer = setTimeout(() => close.current(), CLOSE_MS);
    return () => clearTimeout(timer);
  }, [paused]);
  return (
    <li className={`orokin-card pointer-events-auto flex flex-col gap-1.5 border ${tone} bg-surface/95 p-3 text-12 shadow-xl backdrop-blur`}
      onMouseEnter={() => setHovered(true)} onMouseLeave={() => setHovered(false)}
      // Keyboard focus only: a clicked button keeps the focus too, and its card would never close.
      onFocus={e => setInUse(e.target.matches(":focus-visible"))} onBlur={e => !e.currentTarget.contains(e.relatedTarget) && setInUse(false)}>
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1 text-13 font-bold break-words">{title}</div>
        <button className={BTN} onClick={onClose}>Close</button>
      </div>
      {children}
    </li>
  );
}

function OfferBody({ offer }: { offer: Offer }) {
  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        {offer.item ? (
          <>
            <span className="font-semibold break-words">{offer.item}</span>
            <span className="font-bold text-price-platinum">{offer.price}p</span>
          </>
        ) : (
          <span className="orokin-badge text-void-teal">In-game whisper</span>
        )}
        {offer.listedPrice != null && offer.diffPct != null && (
          <span className={`orokin-badge ${offer.diffPct < 0 ? "text-warning" : "text-success"}`}>
            listed {offer.listedPrice}p · {offer.diffPct > 0 ? "+" : ""}{offer.diffPct}%
          </span>
        )}
        <TrendBadge line={offer} verbose />
        {offer.autoCopied && <span className="orokin-badge text-success">{AUTO_COPIED[offer.autoCopied]}</span>}
      </div>
      <p className={offer.accept ? "text-success" : "text-warning"}>{offer.verdict}</p>
      <div className="flex flex-wrap gap-2">
        <CopyButton label="Copy invite" text={inviteWhisper(offer.from)} />
        <CopyButton label="Copy reply" text={offer.reply} />
        <CopyButton label="2 min" title="Copy the “in a mission” message" text={busyWhisper(offer.from)} />
        {offer.counterReply && (
          <CopyButton label="Counteroffer" title="Copy the counteroffer whisper" text={offer.counterReply} />
        )}
      </div>
    </>
  );
}

function TradeBody({ trade }: { trade: TradeCompleted }) {
  return (
    <>
      <div className={`font-bold ${trade.platinum >= 0 ? "text-price-platinum" : "text-danger"}`}>{signed(trade.platinum)}</div>
      {trade.items.length > 0 && (
        <p className="break-words">{trade.platinum < 0 ? "You got" : "You gave"}: {trade.items.join(", ")}</p>
      )}
      {trade.thankYou && (
        <div><CopyButton label="Copy thank-you" text={trade.thankYou} /></div>
      )}
    </>
  );
}

function AlertBody({ alert, onInspect }: { alert: WatchAlert; onInspect?: (item: InspectedItem) => void }) {
  const variant = [alert.rank != null ? `rank ${alert.rank}` : null, alert.subtype].filter(Boolean).join(", ");
  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        {variant && <span className="orokin-badge text-muted">{variant}</span>}
        <span className="font-bold text-price-platinum">{alert.matchedPrice}p</span>
        <span className="orokin-badge text-success">target {alert.side === "buy" ? "≤" : "≥"} {alert.targetPrice}p</span>
      </div>
      <p className="break-words">
        {alert.side === "buy" ? "Seller" : "Buyer"}: <strong>{alert.player}</strong>{" "}
        <span className="text-muted">({alert.status === "ingame" ? "in game" : "online"})</span>
      </p>
      <div className="flex flex-wrap gap-2">
        <CopyButton label="Copy whisper" text={alert.whisper} />
        {onInspect && (
          <button type="button" className={BTN}
            onClick={() => onInspect({ slug: alert.slug, name: alert.name, rank: alert.rank, subtype: alert.subtype })}>
            View market
          </button>
        )}
      </div>
    </>
  );
}

/** New offers, finished trades and price alerts, on top of whichever page is open. */
export default function ToastStack({ soundAlerts, onInspect }: {
  /** Asked at every alert: quiet hours can begin without anything being rendered. */
  soundAlerts: () => boolean; onInspect?: (item: InspectedItem) => void;
}) {
  const [cards, setCards] = useState<Card[]>([]);
  const nextId = useRef(0);
  // The listeners are registered once and read the setting of the moment.
  const sound = useRef(soundAlerts);
  sound.current = soundAlerts;

  const show = useCallback((card: NewCard) => {
    const id = ++nextId.current;
    setCards(all => [{ ...card, id }, ...all].slice(0, MAX_CARDS));
  }, []);
  const dismiss = (id: number) => setCards(all => all.filter(c => c.id !== id));

  useEffect(() => {
    const offers = listen<Offer>(TAURI_EVENTS.OFFER_RECEIVED, ({ payload }) => {
      if (sound.current()) playOfferSound(payload.accept);
      show({ offer: payload });
    });
    const trades = listen<TradeCompleted>(TAURI_EVENTS.TRADE_COMPLETED, ({ payload }) => {
      if (sound.current()) playSaleSound();
      show({ trade: payload });
    });
    const alerts = listen<WatchAlert>(TAURI_EVENTS.WATCHLIST_ALERT, ({ payload }) => {
      if (sound.current()) playWatchlistSound();
      show({ alert: payload });
    });
    return () => {
      offers.then(off => off());
      trades.then(off => off());
      alerts.then(off => off());
    };
  }, [show]);

  return (
    <ul className="pointer-events-none fixed top-16 right-3 z-50 flex max-h-[calc(100%-5rem)] w-80 flex-col gap-2 overflow-y-auto" aria-live="polite" aria-label="Notifications">
      {cards.map(card => "offer" in card ? (
        <Toast key={card.id} onClose={() => dismiss(card.id)} tone={card.offer.accept ? "border-success/60" : "border-warning/60"}
          title={card.offer.item
            ? <><span className="text-orokin-bright">{card.offer.from}</span> wants to buy</>
            : <><span className="text-orokin-bright">{card.offer.from}</span> whispered you</>}>
          <OfferBody offer={card.offer} />
        </Toast>
      ) : "alert" in card ? (
        <Toast key={card.id} onClose={() => dismiss(card.id)} tone="border-orokin/60"
          title={<>Target price hit · <span className="text-orokin-bright">{card.alert.name}</span></>}>
          <AlertBody alert={card.alert} onInspect={onInspect} />
        </Toast>
      ) : (
        <Toast key={card.id} onClose={() => dismiss(card.id)} tone="border-void-teal/60"
          title={<>Trade completed · <span className="text-orokin-bright">{card.trade.player}</span></>}>
          <TradeBody trade={card.trade} />
        </Toast>
      ))}
    </ul>
  );
}
