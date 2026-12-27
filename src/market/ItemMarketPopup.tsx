import { useState, useEffect, useMemo, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import ItemImg from "../ItemImg";
import { TAURI_COMMANDS } from "../constants/tauri";
import type { WfmItemInfo, WfmItemOrders, WfmPublicOrder, WfmStatPoint } from "../types/market";
import type { WfmCreateOrderArgs } from "../types/tauri";
import { invokeWfm } from "../lib/wfm";
import PriceVolumeChart from "../shared/PriceVolumeChart";
import { bestIngame, chartPoints, isListable, orderWhisper, pickSubtype, recentMedian, statsFor, unitPrice } from "./popupLogic";
import WatchForm from "./WatchForm";

// ── Tailwind class constants (formerly ItemMarketPopup.css) ───────────────────

const IMP_OVERLAY =
  "fixed inset-0 bg-black/65 flex items-center justify-center z-200 p-4";
const IMP_MODAL =
  "orokin-card border-orokin/40 w-full max-w-170 max-h-[calc(85vh_/_var(--ff-scale,1))] flex flex-col overflow-hidden";

const IMP_HEADER =
  "flex items-center justify-between pt-3.5 px-4 pb-3 border-b border-b-orokin/25 bg-linear-to-r from-orokin/10 via-transparent to-void-teal/8 shrink-0";
const IMP_ITEM_IDENTITY = "flex items-center gap-3";
const IMP_THUMB =
  "w-13 h-13 object-contain rounded-6 bg-white/5";
const IMP_THUMB_PLACEHOLDER =
  "w-13 h-13 rounded-6 bg-white/7 flex items-center justify-center text-20 font-bold text-muted";
const IMP_ITEM_NAME = "text-17 font-bold text-orokin-bright";
const IMP_MEDIAN = "text-12 text-muted mt-0.5";
const IMP_MEDIAN_VALUE = "text-ducat font-semibold";
const IMP_CLOSE =
  "bg-transparent border-0 text-muted text-22 cursor-pointer px-1 leading-none transition-colors duration-100 self-start hover:text-danger";

const IMP_CHART_WRAP = "px-4 pt-2 pb-1 shrink-0";

const IMP_RANK_ROW =
  "flex items-center gap-1.5 px-4 py-1.5 border-b border-b-[var(--color-border)] shrink-0";
const IMP_RANK_LABEL = "text-11 text-muted";

const IMP_ORDERS_WRAP =
  "grid grid-cols-2 gap-0 flex-1 overflow-hidden border-t border-t-border/40";
const IMP_COL =
  "flex flex-col min-h-0 overflow-x-hidden overflow-y-auto first:border-r first:border-r-border/40";
const IMP_COL_HEADER =
  "flex justify-between items-center px-2.5 py-1.5 text-10 font-bold uppercase tracking-0.04 text-muted border-b border-b-border/30 shrink-0";
const IMP_COL_BEST = "font-bold text-ducat";
const IMP_COL_SUB = "text-10 font-normal text-muted ml-1";
const IMP_MSG = "px-2.5 py-3 text-11 text-muted text-center";

const IMP_ORDER_ROW =
  "flex items-center gap-1.5 px-2.5 py-1.25 border-b border-b-border/20 text-12 transition-[background] duration-100 last:border-b-0 hover:bg-orokin/6";
const IMP_STATUS_DOT = "w-1.5 h-1.5 rounded-full shrink-0";
const STATUS_DOT: Record<string, string> = {
  ingame: IMP_STATUS_DOT + " bg-success",
  online: IMP_STATUS_DOT + " bg-connected",
  offline: IMP_STATUS_DOT + " bg-muted",
};
const IMP_ORDER_PRICE = "font-bold tabular-nums min-w-13";
const IMP_ORDER_PRICE_SELL = IMP_ORDER_PRICE + " text-success";
const IMP_ORDER_PRICE_BUY = IMP_ORDER_PRICE + " text-void-teal";
const IMP_ORDER_QTY = "text-11 text-muted min-w-6";
const IMP_ORDER_USER =
  "flex-1 whitespace-nowrap overflow-hidden text-ellipsis min-w-0 text-foreground text-11";
const IMP_ORDER_RANK =
  "text-10 text-muted bg-white/8 px-1.25 py-0.25 rounded-3 shrink-0";
const IMP_LIST_BTN =
  "bg-transparent border border-border/60 text-muted text-10 px-1.5 py-0.25 rounded-3 cursor-pointer shrink-0 whitespace-nowrap transition-[background,color,border-color] duration-100 hover:bg-orokin/15 hover:border-orokin hover:text-orokin-bright";
const IMP_COPY_BTN =
  "bg-transparent border border-border/60 text-muted text-11 px-1.25 py-0.25 rounded-3 cursor-pointer shrink-0 leading-1.4 transition-[background,border-color,color] duration-100 hover:bg-white/6 hover:border-copy-hover/60 hover:text-foreground";
const IMP_COPY_BTN_DONE =
  IMP_COPY_BTN + " border-confirm/50! text-success!";

const IMP_ACTION_BAR =
  "px-3.5 py-2.5 border-t border-t-border/50 shrink-0 bg-black/12";
const IMP_EDIT_BAR = "flex items-center gap-1.5";
const IMP_ACTION_SELL =
  "text-12 font-semibold px-4 py-1.5 rounded-5 cursor-pointer border mr-2 transition-[background] duration-100 bg-success/15 border-[var(--color-success)] text-success hover:bg-success/28";
const IMP_ACTION_BUY =
  "text-12 font-semibold px-4 py-1.5 rounded-5 cursor-pointer border mr-2 transition-[background] duration-100 bg-void-teal/15 border-void-teal text-void-teal hover:bg-void-teal/28";
const IMP_EDIT_LABEL = "text-12 text-muted";
const IMP_EDIT_INPUT =
  "bg-[var(--color-background)] border border-[var(--color-border)] rounded-5 text-foreground text-13 px-1.75 py-1 w-17.5 outline-none focus:border-orokin";
const IMP_EDIT_INPUT_SM =
  "bg-[var(--color-background)] border border-[var(--color-border)] rounded-5 text-foreground text-13 px-1.75 py-1 w-12 outline-none focus:border-orokin";

const IMP_CREATE_FORM = "flex flex-col gap-1.5";
const IMP_CREATE_ROW = "flex items-center gap-2 flex-wrap";
const IMP_CREATE_LABEL = "text-11 text-muted shrink-0";
const IMP_TYPE_BTNS = "flex gap-0.75";
const IMP_TYPE_BTN =
  "bg-white/5 border border-border/60 text-muted text-11 px-2.5 py-0.75 rounded-4 cursor-pointer";
const IMP_TYPE_BTN_ACTIVE =
  "bg-orokin/20 border border-orokin text-orokin-bright text-11 px-2.5 py-0.75 rounded-4 cursor-pointer";
const IMP_NUM_INPUT =
  "bg-black/25 border border-border/80 rounded-4 text-foreground text-12 px-2 py-1 outline-none w-18 focus:border-orokin";
const IMP_NUM_INPUT_SM =
  "bg-black/25 border border-border/80 rounded-4 text-foreground text-12 px-2 py-1 outline-none w-12 focus:border-orokin";
const IMP_PLAT_LABEL = "text-12 text-ducat";
const IMP_POST_BTN =
  "bg-orokin border-0 rounded-5 text-background text-12 font-semibold px-4 py-1.25 cursor-pointer transition-[opacity] duration-100 hover:opacity-85 disabled:opacity-40 disabled:cursor-default";
const IMP_CREATE_ERROR = "text-11 text-danger";
const IMP_CREATE_SUCCESS = "text-12 font-semibold text-success";
const IMP_LOGIN_HINT =
  "px-3.5 py-2.5 text-11 text-muted text-center border-t border-t-border/50 bg-black/12";

// ── Types ─────────────────────────────────────────────────────────────────────

interface EditMode {
  pt: number;
  qty: number;
  visible: boolean;
  /** Units per trade of the edited order, if it is a bulk one. */
  perTrade?: number;
  onPtChange: (v: number) => void;
  onQtyChange: (v: number) => void;
  onVisibleChange: (v: boolean) => void;
  onSave: () => void;
  saving: boolean;
  /** Why the last save failed, if it did. */
  error: string;
}

interface Props {
  urlName: string;
  displayName: string;
  imageName?: string;
  onClose: () => void;
  isLoggedIn: boolean;
  myUsername?: string;
  editMode?: EditMode;
  /** Pre-selected mod rank when opening from a rank-specific inventory chip. */
  prefillModRank?: number;
  /** Pre-selected subtype (relic refinement and the like). */
  prefillSubtype?: string;
  /** Called after a new order reached warframe.market. */
  onOrderPosted?: () => void;
}

function fmt(n: number) { return Math.round(n).toLocaleString("tr-TR"); }

// ── Price history ─────────────────────────────────────────────────────────────

const PERIODS = [14, 30, 90] as const;

/** Every period is cut from the 90 days already loaded; changing it asks nothing. */
function PriceHistory({ stats, subtype, rank, liveSell, liveBuy, name }: {
  stats: WfmStatPoint[]; subtype: string | null; rank: number;
  liveSell: number | null; liveBuy: number | null; name: string;
}) {
  const [days, setDays] = useState<(typeof PERIODS)[number]>(30);
  const chart = useMemo(() => chartPoints(statsFor(stats, subtype), days, rank), [stats, subtype, days, rank]);
  // The live orders are for `rank`; next to another rank's history they would mislead.
  const comparable = chart.rank == null || chart.rank === rank;
  return (
    <div className={IMP_CHART_WRAP}>
      <PriceVolumeChart points={chart.points} label={`${name} ${days} günlük fiyat ve hacim grafiği`}
        // A small window keeps its room for the orders.
        height={window.innerHeight < 680 ? 84 : 132}
        liveSell={comparable ? liveSell : null} liveBuy={comparable ? liveBuy : null}
        toolbar={
          <div className={IMP_TYPE_BTNS + " items-center"} role="group" aria-label="Grafik dönemi">
            {chart.rank != null && <span className={IMP_ORDER_RANK} title="Grafikteki mod seviyesi">r{chart.rank}</span>}
            {PERIODS.map(p => (
              <button key={p} type="button" className={p === days ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN}
                aria-pressed={p === days} title={`Son ${p} gün`} onClick={() => setDays(p)}>
                {p}G
              </button>
            ))}
          </div>
        } />
    </div>
  );
}

// ── Order row ─────────────────────────────────────────────────────────────────

function StatusDot({ status }: { status: string }) {
  const label = status === "ingame" ? "Oyunda" : status === "online" ? "Çevrimiçi" : "Çevrimdışı";
  return <span className={STATUS_DOT[status] ?? STATUS_DOT.offline} title={label} />;
}

function OrderRow({ o, type, displayName, onList }: {
  o: WfmPublicOrder; type: "sell" | "buy"; displayName?: string; onList?: (price: number) => void;
}) {
  const [copied, setCopied] = useState(false);
  const mounted = useRef(true);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; clearTimeout(timer.current); };
  }, []);

  const whisper = orderWhisper(o, type, displayName ?? "");

  const copyWhisper = () => {
    navigator.clipboard.writeText(whisper).then(() => {
      // The popup may have closed while the clipboard was busy.
      if (!mounted.current) return;
      clearTimeout(timer.current);
      setCopied(true);
      timer.current = setTimeout(() => setCopied(false), 1500);
    }).catch(() => {});
  };

  return (
    <div className={IMP_ORDER_ROW + (o.user.status === "offline" ? " opacity-50" : "")}>
      <span className={type === "sell" ? IMP_ORDER_PRICE_SELL : IMP_ORDER_PRICE_BUY}>{fmt(o.platinum)}p</span>
      <span className={IMP_ORDER_QTY}>×{o.quantity}</span>
      {(o.perTrade ?? 1) > 1 && (
        <span className={IMP_ORDER_RANK} title={`Fiyat ${o.perTrade} adetlik paket için`}>{o.perTrade}'li</span>
      )}
      <StatusDot status={o.user.status} />
      <span className={IMP_ORDER_USER}>{o.user.ingameName}</span>
      {o.rank !== undefined && <span className={IMP_ORDER_RANK}>r{o.rank}</span>}
      {displayName && (
        <button
          className={copied ? IMP_COPY_BTN_DONE : IMP_COPY_BTN}
          onClick={copyWhisper}
          title={whisper}
        >
          {copied ? "✓" : "📋"}
        </button>
      )}
      {onList && (
        <button className={IMP_LIST_BTN} onClick={() => onList(unitPrice(o))} title="Bu fiyattan ilan aç">
          {type === "sell" ? "↓ Eşitle" : "↑ Eşitle"}
        </button>
      )}
    </div>
  );
}

// ── Create order form ─────────────────────────────────────────────────────────

/** What the form starts from. A new object overwrites its price and type. */
interface Prefill { price: number; type: "sell" | "buy" }

function CreateOrderForm({ urlName, itemInfo, onItemInfo, prefill, modRank, modMaxRank, onModRankChange, subtype, onPosted, onDone }: {
  urlName: string;
  itemInfo: WfmItemInfo | null;
  onItemInfo: (info: WfmItemInfo) => void;
  prefill: Prefill;
  modRank: number;
  modMaxRank: number | null;
  onModRankChange: (r: number) => void;
  subtype: string | null;
  onPosted?: () => void;
  onDone: () => void;
}) {
  const [orderType, setOrderType] = useState<"sell" | "buy">(prefill.type);
  const [price, setPrice]         = useState(prefill.price);
  const [qty, setQty]             = useState(1);
  const [visible, setVisible]     = useState(true);
  const [loading, setLoading]     = useState(false);
  const [error, setError]         = useState("");
  const [success, setSuccess]     = useState(false);
  const doneTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(doneTimer.current), []);

  // "Eşitle" while the form is open: take the new price and type, and keep an
  // earlier success from closing the form.
  useEffect(() => {
    clearTimeout(doneTimer.current);
    setOrderType(prefill.type);
    setPrice(prefill.price);
    setError("");
    setSuccess(false);
  }, [prefill]);

  const submit = async () => {
    setLoading(true); setError("");
    try {
      let info = itemInfo;
      if (!info) {
        info = await invokeWfm<WfmItemInfo | null>(TAURI_COMMANDS.WFM_GET_ITEM_INFO, { urlName }).catch(() => null);
        if (info?.id) {
          onItemInfo(info);
          // The rank and subtype choices only appear now; let the user see them first.
          if (info.subtypes?.length || info.modMaxRank) throw new Error("Eşya bilgisi yüklendi. Seçimleri kontrol edip tekrar yayınla.");
        }
      }
      if (!info?.id) throw new Error("Bu eşya warframe.market'te tek başına satılmıyor. Bunun yerine tam seti listelemeyi dene.");
      const args: WfmCreateOrderArgs = {
        itemId: info.id, orderType, platinum: price, quantity: qty, visible,
        modRank: modMaxRank !== null ? modRank : null,
        subtype,
        perTrade: info.bulkTradable ? 1 : null,
      };
      await invokeWfm(TAURI_COMMANDS.WFM_CREATE_ORDER, args);
      onPosted?.();
      setSuccess(true);
      doneTimer.current = setTimeout(onDone, 1500);
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
    setLoading(false);
  };

  return (
    <div className={IMP_CREATE_FORM}>
      <div className={IMP_CREATE_ROW}>
        <div className={IMP_TYPE_BTNS}>
          <button className={orderType === "sell" ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN} onClick={() => setOrderType("sell")}>Satış</button>
          <button className={orderType === "buy" ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN} onClick={() => setOrderType("buy")}>Alış</button>
        </div>
        <label className={IMP_CREATE_LABEL}>Fiyat</label>
        <input type="number" value={price} min={1} step={1} onChange={e => setPrice(Math.round(+e.target.value))} className={IMP_NUM_INPUT} />
        <span className={IMP_PLAT_LABEL}>p</span>
        <label className={IMP_CREATE_LABEL}>Adet</label>
        <input type="number" value={qty} min={1} max={99} onChange={e => setQty(+e.target.value)} className={IMP_NUM_INPUT_SM} />
        {modMaxRank !== null && (
          <>
            <label className={IMP_CREATE_LABEL}>Seviye</label>
            <input type="number" value={modRank} min={0} max={modMaxRank}
              onChange={e => onModRankChange(Math.max(0, Math.min(modMaxRank, Math.round(+e.target.value))))}
              className={IMP_NUM_INPUT_SM} title={`Mod seviyesi (0–${modMaxRank})`} />
          </>
        )}
        <div className={IMP_TYPE_BTNS + " ml-auto"}>
          <button className={visible ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN} onClick={() => setVisible(true)} title="İlan warframe.market'te görünür">Görünür</button>
          <button className={!visible ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN} onClick={() => setVisible(false)} title="İlan kaydedilir ama diğer oyunculardan gizlenir">Gizli</button>
        </div>
        <button className={IMP_POST_BTN} onClick={submit}
          // Once posted, the form stays for a moment: a second click there would list the item twice.
          disabled={loading || success || !isListable(price, qty)}>
          {loading ? "…" : "Yayınla"}
        </button>
      </div>
      {success && <div className={IMP_CREATE_SUCCESS}>✓ İlan {visible ? "görünür" : "gizli"} olarak yayınlandı!</div>}
      {!success && error && <div className={IMP_CREATE_ERROR}>{error}</div>}
    </div>
  );
}

// ── Main popup ────────────────────────────────────────────────────────────────

export default function ItemMarketPopup({ urlName, displayName, imageName, onClose, isLoggedIn, editMode, prefillModRank, prefillSubtype, onOrderPosted }: Props) {
  const [orders, setOrders]     = useState<{ sell: WfmPublicOrder[]; buy: WfmPublicOrder[] } | null>(null);
  const [stats, setStats]       = useState<WfmStatPoint[]>([]);
  const [loadingO, setLoadingO] = useState(true);
  const [loadingS, setLoadingS] = useState(true);
  const [ordersError, setOrdersError] = useState("");
  const [showForm, setShowForm] = useState(false);
  const [prefill, setPrefill]   = useState<Prefill>({ price: 0, type: "sell" });
  const [showWatch, setShowWatch] = useState(false);
  const [watchNote, setWatchNote] = useState<string | null>(null);

  // Mod rank state — lifted here so orders re-fetch when rank changes
  const [modRankInput, setModRankInput] = useState(prefillModRank ?? 0);
  const [modRank, setModRank]           = useState(prefillModRank ?? 0);
  const [itemInfo, setItemInfo]         = useState<WfmItemInfo | null>(null);
  const [infoLoaded, setInfoLoaded]     = useState(false);
  const [chosenSubtype, setSubtype]     = useState(prefillSubtype);
  const modMaxRank = itemInfo?.modMaxRank || null;
  const subtypes = itemInfo?.subtypes ?? [];
  const subtype = pickSubtype(subtypes, chosenSubtype);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const handleModRankChange = (r: number) => {
    setModRankInput(r);
    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => setModRank(r), 350);
  };

  // Don't let a pending rank change fire after the popup closed.
  useEffect(() => () => { if (debounceRef.current) clearTimeout(debounceRef.current); }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  // Fetch item info once: it decides the rank and subtype choices
  useEffect(() => {
    invoke<WfmItemInfo | null>(TAURI_COMMANDS.WFM_GET_ITEM_INFO, { urlName })
      .then(info => { if (info?.id) setItemInfo(info); })
      .catch(() => {})
      .finally(() => setInfoLoaded(true));
    invoke<WfmStatPoint[]>("wfm_get_item_statistics", { urlName })
      .then(s => { setStats(Array.isArray(s) ? s : []); setLoadingS(false); })
      .catch(() => setLoadingS(false));
  }, [urlName]); // eslint-disable-line

  // Re-fetch orders whenever the item, mod rank or subtype changes
  useEffect(() => {
    // Without the item info the first answer would mix every variant.
    if (!infoLoaded) return;
    // Commands run concurrently, so an older request can answer after a newer one.
    let stale = false;
    setLoadingO(true);
    setOrders(null); // Another variant's prices must not seed a new listing.
    setOrdersError("");
    invoke<WfmItemOrders>("wfm_get_item_orders", {
      urlName,
      modRank: modMaxRank !== null ? modRank : undefined,
      subtype: subtype ?? undefined,
    })
      .then(o => { if (!stale) { setOrders(o); setLoadingO(false); } })
      .catch(e => { if (!stale) { setOrdersError(String(e)); setLoadingO(false); } });
    return () => { stale = true; };
  }, [urlName, infoLoaded, modRank, modMaxRank, subtype]); // eslint-disable-line

  const lowestSell  = orders?.sell[0] && unitPrice(orders.sell[0]);
  const highestBuy  = orders?.buy[0] && unitPrice(orders.buy[0]);
  const shownStats  = statsFor(stats, subtype);
  const median48h   = useMemo(() => recentMedian(statsFor(stats, subtype), modRank), [stats, subtype, modRank]);

  const openForm = (type: "sell" | "buy", price?: number) => {
    const fallback = type === "sell" ? (lowestSell ?? median48h ?? 0) : (highestBuy ?? median48h ?? 0);
    // Always whole platinum — market shows decimals but you can't trade fractions.
    setPrefill({ price: Math.round(price ?? fallback), type });
    setShowForm(true);
  };

  // "Eşitle" on an order row. In edit mode the edit bar is the form, and a bulk
  // order is priced per bundle.
  const matchPrice = (type: "sell" | "buy", unit: number) => {
    if (editMode) editMode.onPtChange(unit * (editMode.perTrade || 1));
    else openForm(type, unit);
  };

  return (
    <div className={IMP_OVERLAY} onClick={onClose}>
      <div className={IMP_MODAL} role="dialog" aria-modal="true" aria-label={displayName} onClick={e => e.stopPropagation()}>

        {/* ── Header ── */}
        <div className={IMP_HEADER}>
          <div className={IMP_ITEM_IDENTITY}>
            <ItemImg imageName={imageName} size={52}
              className={IMP_THUMB} fallbackClassName={IMP_THUMB_PLACEHOLDER} fallbackText="P" />
            <div>
              <div className={IMP_ITEM_NAME}>{displayName}</div>
              {median48h && <div className={IMP_MEDIAN}>48 saatlik medyan <span className={IMP_MEDIAN_VALUE}>{fmt(median48h)}p</span></div>}
            </div>
          </div>
          <div className="flex items-center gap-3">
            {watchNote && <span className={IMP_CREATE_SUCCESS} role="status">{watchNote}</span>}
            {/* Waits for the item info: it decides which rank and subtype are watched. */}
            <button type="button" className={IMP_LIST_BTN + " text-11! py-1!"} disabled={!infoLoaded} aria-expanded={showWatch}
              title="Hedef fiyata ulaşılınca haber ver" onClick={() => { setShowWatch(v => !v); setWatchNote(null); }}>
              🔔 Alarm Kur
            </button>
            <button className={IMP_CLOSE} onClick={onClose} aria-label="Kapat" title="Kapat (Esc)">×</button>
          </div>
        </div>

        {showWatch && (
          <WatchForm slug={urlName} name={displayName} subtype={subtype ?? prefillSubtype ?? null}
            rank={modMaxRank !== null ? modRankInput : prefillModRank ?? null}
            bestSell={lowestSell} bestBuy={highestBuy}
            onDone={note => { setShowWatch(false); setWatchNote(note); }} />
        )}

        {/* ── Price chart ── */}
        {!loadingS && shownStats.length > 0 && (
          <PriceHistory stats={stats} subtype={subtype} rank={modRank} name={displayName}
            liveSell={bestIngame(orders?.sell)} liveBuy={bestIngame(orders?.buy)} />
        )}

        {/* ── Rank selector (mods/arcanes only) ── */}
        {modMaxRank !== null && (
          <div className={IMP_RANK_ROW}>
            <span className={IMP_RANK_LABEL}>Gösterilen seviye</span>
            <input
              type="number" value={modRankInput} min={0} max={modMaxRank}
              onChange={e => handleModRankChange(Math.max(0, Math.min(modMaxRank, Math.round(+e.target.value))))}
              className={IMP_NUM_INPUT_SM}
            />
            <span className={IMP_RANK_LABEL}>/ {modMaxRank}</span>
          </div>
        )}

        {/* ── Subtype selector (relics, veiled rivens, …) ── */}
        {subtypes.length > 0 && (
          <div className={IMP_RANK_ROW + " flex-wrap"} role="group" aria-label="Alt tür">
            <span className={IMP_RANK_LABEL}>Alt tür</span>
            {subtypes.map(s => (
              <button key={s} className={s === subtype ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN}
                aria-pressed={s === subtype} onClick={() => setSubtype(s)}>
                {s}
              </button>
            ))}
          </div>
        )}

        {/* ── Orders ── */}
        <div className={IMP_ORDERS_WRAP}>
          {/* Sell column */}
          <div className={IMP_COL}>
            <div className={IMP_COL_HEADER}>
              <span>Satıcılar <span className={IMP_COL_SUB}>senin aldığın</span></span>
              {lowestSell && <span className={IMP_COL_BEST}>En ucuz: {fmt(lowestSell)}p</span>}
            </div>
            {loadingO ? <div className={IMP_MSG}>Yükleniyor…</div> :
             ordersError ? <div className={IMP_MSG + " px-2.5! py-2! text-11! text-danger!"}>{ordersError}</div> :
             !orders?.sell.length ? <div className={IMP_MSG}>Satıcı bulunamadı</div> :
             orders.sell.map((o, i) => (
               <OrderRow key={o.id ?? i} o={o} type="sell" displayName={displayName}
                 onList={isLoggedIn ? (p) => matchPrice("sell", p) : undefined} />
             ))
            }
          </div>

          {/* Buy column */}
          <div className={IMP_COL}>
            <div className={IMP_COL_HEADER}>
              <span>Alıcılar <span className={IMP_COL_SUB}>senin sattığın</span></span>
              {highestBuy && <span className={IMP_COL_BEST}>En iyi teklif: {fmt(highestBuy)}p</span>}
            </div>
            {loadingO ? <div className={IMP_MSG}>Yükleniyor…</div> :
             ordersError ? <div className={IMP_MSG}>—</div> :
             !orders?.buy.length ? <div className={IMP_MSG}>Alıcı bulunamadı</div> :
             orders.buy.map((o, i) => (
               <OrderRow key={o.id ?? i} o={o} type="buy" displayName={displayName}
                 onList={isLoggedIn ? (p) => matchPrice("buy", p) : undefined} />
             ))
            }
          </div>
        </div>

        {/* ── Action bar ── */}
        {editMode ? (
          <div className={IMP_ACTION_BAR + " " + IMP_EDIT_BAR + " flex-wrap"}>
            <span className={IMP_EDIT_LABEL}>Fiyat</span>
            <input className={IMP_EDIT_INPUT} type="number" min={1} value={editMode.pt}
              onChange={e => editMode.onPtChange(+e.target.value)} />
            <span className={IMP_EDIT_LABEL}>p</span>
            <span className={IMP_EDIT_LABEL + " ml-2"}>Adet</span>
            <input className={IMP_EDIT_INPUT_SM} type="number" min={1} value={editMode.qty}
              onChange={e => editMode.onQtyChange(+e.target.value)} />
            <div className={IMP_TYPE_BTNS + " ml-2"}>
              <button className={editMode.visible ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN} onClick={() => editMode.onVisibleChange(true)}>Görünür</button>
              <button className={!editMode.visible ? IMP_TYPE_BTN_ACTIVE : IMP_TYPE_BTN} onClick={() => editMode.onVisibleChange(false)}>Gizli</button>
            </div>
            <button className={IMP_ACTION_SELL + " ml-auto disabled:cursor-default disabled:opacity-50"} onClick={editMode.onSave}
              disabled={editMode.saving || !isListable(editMode.pt, editMode.qty)}>{editMode.saving ? "Kaydediliyor…" : "Kaydet"}</button>
            <button className={IMP_ACTION_BUY} onClick={onClose}>Vazgeç</button>
            {editMode.error && <div className={IMP_CREATE_ERROR + " basis-full"} role="alert">{editMode.error}</div>}
          </div>
        ) : isLoggedIn ? (
          <div className={IMP_ACTION_BAR + " " + IMP_EDIT_BAR}>
            {!showForm ? (
              <>
                <button className={IMP_ACTION_SELL} onClick={() => openForm("sell")}>
                  + Satış ilanı {lowestSell ? `(${fmt(lowestSell)}p)` : ""}
                </button>
                <button className={IMP_ACTION_BUY} onClick={() => openForm("buy")}>
                  + Alış ilanı {highestBuy ? `(${fmt(highestBuy)}p)` : ""}
                </button>
              </>
            ) : (
              <CreateOrderForm urlName={urlName} itemInfo={itemInfo} onItemInfo={setItemInfo} prefill={prefill}
                modRank={modRankInput} modMaxRank={modMaxRank} onModRankChange={handleModRankChange} subtype={subtype}
                onPosted={onOrderPosted} onDone={() => { setShowForm(false); }} />
            )}
          </div>
        ) : (
          <div className={IMP_LOGIN_HINT}>İlan açmak için "İlanlar ve mesajlar" sekmesinden warframe.market'e giriş yap.</div>
        )}
      </div>
    </div>
  );
}
