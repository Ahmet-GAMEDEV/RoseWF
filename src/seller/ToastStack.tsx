import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "../constants/tauri";
import { inviteWhisper, signed, TrendBadge } from "./lines";
import { playOfferSound, playSaleSound } from "./sound";
import { BTN, CopyButton } from "./tableTools";
import type { Offer, TradeCompleted } from "./types";

const CLOSE_MS = 18_000;
/** Older cards give way; offers stay listed on the seller page anyway. */
const MAX_CARDS = 4;

type Card = { id: number } & ({ offer: Offer } | { trade: TradeCompleted });
type NewCard = { offer: Offer } | { trade: TradeCompleted };

/** The window's focus, so a card is not gone before the player is back from the game. */
function useWindowFocus() {
  const [focused, setFocused] = useState(() => document.hasFocus());
  useEffect(() => {
    const update = () => setFocused(document.hasFocus());
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
    };
  }, []);
  return focused;
}

function Toast({ tone, title, onClose, children }: {
  tone: string; title: ReactNode; onClose: () => void; children: ReactNode;
}) {
  const windowFocused = useWindowFocus();
  const [hovered, setHovered] = useState(false);
  const [inUse, setInUse] = useState(false);
  const paused = !windowFocused || hovered || inUse;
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
      onFocus={() => setInUse(true)} onBlur={e => !e.currentTarget.contains(e.relatedTarget) && setInUse(false)}>
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1 text-13 font-bold break-words">{title}</div>
        <button className={BTN} onClick={onClose}>Kapat</button>
      </div>
      {children}
    </li>
  );
}

function OfferBody({ offer }: { offer: Offer }) {
  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        <span className="font-semibold break-words">{offer.item}</span>
        <span className="font-bold text-price-platinum">{offer.price}p</span>
        {offer.listedPrice != null && offer.diffPct != null && (
          <span className={`orokin-badge ${offer.diffPct < 0 ? "text-warning" : "text-success"}`}>
            ilan {offer.listedPrice}p · {offer.diffPct > 0 ? "+" : ""}{offer.diffPct}%
          </span>
        )}
        <TrendBadge line={offer} verbose />
      </div>
      <p className={offer.accept ? "text-success" : "text-warning"}>{offer.verdict}</p>
      <div className="flex flex-wrap gap-2">
        <CopyButton label="Davet kopyala" text={inviteWhisper(offer.from)} />
        <CopyButton label="Cevabı kopyala" text={offer.reply} />
      </div>
    </>
  );
}

function TradeBody({ trade }: { trade: TradeCompleted }) {
  return (
    <>
      <div className={`font-bold ${trade.platinum >= 0 ? "text-price-platinum" : "text-danger"}`}>{signed(trade.platinum)}</div>
      {trade.items.length > 0 && <p className="break-words">Verdiğin: {trade.items.join(", ")}</p>}
      {trade.thankYou && (
        <div><CopyButton label="Teşekkür kopyala" text={trade.thankYou} /></div>
      )}
    </>
  );
}

/** New offers and finished trades, on top of whichever page is open. */
export default function ToastStack({ soundAlerts }: { soundAlerts: boolean }) {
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
      if (sound.current) playOfferSound(payload.accept);
      show({ offer: payload });
    });
    const trades = listen<TradeCompleted>(TAURI_EVENTS.TRADE_COMPLETED, ({ payload }) => {
      if (sound.current) playSaleSound();
      show({ trade: payload });
    });
    return () => {
      offers.then(off => off());
      trades.then(off => off());
    };
  }, [show]);

  return (
    <ul className="pointer-events-none fixed top-16 right-3 z-50 flex max-h-[calc(100%-5rem)] w-80 flex-col gap-2 overflow-y-auto" aria-live="polite" aria-label="Bildirimler">
      {cards.map(card => "offer" in card ? (
        <Toast key={card.id} onClose={() => dismiss(card.id)} tone={card.offer.accept ? "border-success/60" : "border-warning/60"}
          title={<><span className="text-orokin-bright">{card.offer.from}</span> almak istiyor</>}>
          <OfferBody offer={card.offer} />
        </Toast>
      ) : (
        <Toast key={card.id} onClose={() => dismiss(card.id)} tone="border-void-teal/60"
          title={<>Takas tamamlandı · <span className="text-orokin-bright">{card.trade.player}</span></>}>
          <TradeBody trade={card.trade} />
        </Toast>
      ))}
    </ul>
  );
}
