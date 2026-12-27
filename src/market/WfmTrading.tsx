import { useState, useEffect, useRef, useMemo, memo } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import ItemMarketPopup from "./LazyItemMarketPopup";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useClickOutside } from "../shared/useClickOutside";
import { TAURI_COMMANDS, TAURI_EVENTS } from "../constants/tauri";
import type { WfmAuction, WfmItem, WfmManagedOrder, WfmWhisper } from "../types/market";
import type { WfmCredentials, WfmSaveCredentialsArgs, WfmSession, WfmSetAuctionVisibleArgs, WfmUpdateOrderArgs } from "../types/tauri";
import { invokeWfm } from "../lib/wfm";
import { appendWhisper } from "./whispers";
import { coalesce } from "./coalesce";

// ── Types ─────────────────────────────────────────────────────────────────────

interface Props {
  wfmItems: WfmItem[];
  imageMap: Map<string, string>;
  onNewWhisper: () => void;
  onLoginChange: (username: string | null) => void;
  /** Bumped whenever a buy or sell order changed, so the orders reload. The
   *  seller never touches riven auctions, so those are left alone. */
  refreshKey: number;
  /** The seller sets the online status itself; do not fight over it. */
  autoStatus: boolean;
  /** Nobody can see the window: the status is not polled until it is back. */
  windowHidden: boolean;
}

function fmt(n: number) { return n.toLocaleString("tr-TR"); }

// ─── WFM classes (Tailwind) ──────────────────────────────────────────────────
const WFM_LOGIN_WRAP  = "flex-1 flex items-center justify-center p-6";
const WFM_LOGIN_CARD  = "orokin-card border-orokin/40 p-6 w-full max-w-85 flex flex-col gap-3";
const WFM_LOGIN_TITLE = "text-14 font-bold text-orokin-bright";
const WFM_LOGIN_DESC  = "text-12 text-muted leading-normal";
const WFM_FIELD       = "flex flex-col gap-1";
const WFM_FIELD_LABEL = "text-11 text-muted shrink-0 min-w-20";
const WFM_INPUT       = "bg-background border border-border rounded-6 text-foreground text-12 px-2 py-1.25 outline-none transition-[border-color] duration-100 w-full focus:border-orokin/60";
const WFM_ERROR       = "text-12 text-danger py-1";
const WFM_REMEMBER    = "flex items-center gap-1.5 text-12 text-muted cursor-pointer select-none";
const WFM_BTN_PRIMARY = "bg-orokin border-0 rounded-6 text-background text-13 font-bold px-4 py-2 cursor-pointer transition-[opacity] duration-100 hover:opacity-85 disabled:opacity-40 disabled:cursor-default";
const WFM_ALT_NOTE    = "text-11 text-muted leading-normal mt-2";
const WFM_ALT_LINK    = "select-all text-info";
const WFM_TRADING     = "flex flex-col h-full overflow-hidden gap-3 p-3";
const WFM_HEADER      = "orokin-card flex items-center px-2 shrink-0 gap-2";
const WFM_TABS        = "flex gap-1";
const WFM_TAB         = "cursor-pointer border-0 border-b-2 border-solid border-transparent bg-transparent text-muted text-12 font-semibold px-2.5 py-2 hover:text-foreground";
const WFM_TAB_ON      = "cursor-pointer border-0 border-b-2 border-solid border-orokin bg-linear-to-t from-orokin/12 to-transparent text-orokin-bright text-12 font-semibold px-2.5 py-2";
const WFM_BADGE       = "orokin-badge text-danger ml-1 align-middle";
const WFM_SESSION     = "flex items-center gap-1.25 ml-auto";
const WFM_STATUS_WRAP = "relative";
const WFM_STATUS_BTN  = "flex items-center gap-1 rounded-6 border border-border bg-background px-1.5 py-0.75 text-11 text-foreground cursor-pointer disabled:cursor-default disabled:opacity-60 hover:enabled:border-orokin/50";
const WFM_STATUS_MENU = "absolute top-[calc(100%+4px)] right-0 z-20 min-w-32 rounded-4 border border-border bg-surface p-1 shadow-[0_6px_18px_rgba(0,0,0,.45)]";
const WFM_STATUS_ITEM = "flex w-full items-center gap-1.5 rounded-3 px-1.25 py-0.75 text-11 text-foreground cursor-pointer bg-transparent border-0 text-left hover:bg-white/5";
const WFM_STATUS_DOT  = "inline-block w-2 h-2 rounded-full shrink-0";
const WFM_STATUS_META = {
  online:    { label: "Çevrimiçi",       dot: "bg-success",    text: "text-success" },
  ingame:    { label: "Oyunda",          dot: "bg-state-void",  text: "text-state-void" },
  invisible: { label: "Görünmez",        dot: "bg-muted",       text: "text-muted" },
} as const;
const WFM_USERNAME    = "text-12 text-foreground font-semibold";
const WFM_LOGOUT      = "bg-transparent border-0 text-muted text-14 cursor-pointer px-0.5 leading-none transition-[color] duration-100 hover:text-danger";
const WFM_PANEL       = "orokin-card flex-1 min-h-0 overflow-y-auto px-3.5 py-2.5 flex flex-col gap-1";
const WFM_SECTION_LABEL = "orokin-eyebrow pt-0.5 pb-1";
const WFM_SECTION_ROW = "flex items-center gap-0";
const WFM_REFRESH     = "bg-transparent border-0 text-muted text-14 cursor-pointer pl-1.5 leading-none transition-[color] duration-100 hover:text-foreground";
const WFM_BULK        = "bg-transparent border border-border/50 rounded-3 text-9 font-bold px-1.25 py-0.25 cursor-pointer whitespace-nowrap normal-case tracking-normal ml-1 transition-[background,border-color,color] duration-100";
const WFM_BULK_SHOW   = `${WFM_BULK} text-success hover:bg-success/12 hover:border-[var(--color-success)]`;
const WFM_BULK_HIDE   = `${WFM_BULK} text-muted hover:bg-white/6 hover:border-muted/50 hover:text-foreground`;
const WFM_EMPTY       = "p-5 text-center text-12 text-muted";
const WFM_VIS_BTN     = "bg-transparent border-0 cursor-pointer text-13 p-0 leading-none opacity-70 shrink-0 transition-[opacity] duration-100 hover:opacity-100";
const WFM_SEARCH      = "w-full bg-background border border-border rounded-6 text-foreground text-12 px-2 py-1.25 mb-1.5 outline-none focus:border-orokin/60";
const WFM_ORDERS      = "flex flex-col gap-0.5";
const WFM_ORDER_ROW   = "flex items-center gap-1.5 px-2 py-1.25 bg-white/3 border border-border/50 rounded-6 transition-colors hover:bg-orokin/6";
const WFM_TYPE        = "orokin-badge shrink-0";
const WFM_TYPES       = { sell: `${WFM_TYPE} text-success`, buy: `${WFM_TYPE} text-info`, direct: `${WFM_TYPE} text-direct-trade`, auction: `${WFM_TYPE} text-ducat` } as const;
const WFM_ORDER_NAME  = "flex-1 text-12 text-foreground truncate min-w-0";
const WFM_ORDER_PRICE = "text-12 font-bold text-ducat shrink-0 tabular-nums";
const WFM_ORDER_QTY   = "text-11 text-muted shrink-0 min-w-6";
const WFM_BUYOUT      = "text-11 text-muted shrink-0 min-w-15";
const WFM_SM_BASE     = "border rounded-3 text-11 px-1.75 py-0.5 cursor-pointer whitespace-nowrap transition-[background,color] duration-100";
const WFM_SM_OFF      = `${WFM_SM_BASE} bg-white/6 border-border/50 text-muted hover:bg-white/12 hover:text-foreground`;
const WFM_SM_DEL      = `${WFM_SM_BASE} bg-white/6 border-border/50 text-muted hover:bg-white/12 hover:border-danger hover:text-danger`;
const WFM_SM_SAVE     = `${WFM_SM_BASE} bg-white/6 border-[var(--color-success)] text-success hover:bg-white/12 hover:text-foreground`;
const WFM_SM_INVITE   = `${WFM_SM_BASE} bg-white/6 border-[var(--color-accent)] text-accent hover:bg-white/12 hover:text-foreground`;
const WFM_AE_OVERLAY  = "fixed inset-0 bg-black/60 flex items-center justify-center z-1000";
const WFM_AE_CARD     = "orokin-card border-orokin/40 w-75 max-w-[95vw] flex flex-col overflow-hidden";
const WFM_AE_HEADER   = "flex items-center gap-2 px-3.5 py-3 border-b border-border";
const WFM_AE_TITLE    = "text-14 font-semibold text-orokin-bright";
const WFM_RIVEN_MOD   = "italic text-muted text-[0.92em]";
const WFM_AE_BODY     = "flex flex-col gap-3 p-3.5";
const WFM_AE_FIELD    = "flex flex-col gap-1.25";
const WFM_AE_LABEL    = "text-11 text-muted";
const WFM_AE_VIS_ROW  = "flex gap-1";
const WFM_VIS_ON      = `${WFM_SM_BASE} bg-orokin/20 border-orokin text-orokin-bright`;
const WFM_AE_HINT     = "text-10 text-muted italic";
const WFM_AE_TYPE_WARN = "block mt-1 text-10 text-ducat";
const WFM_AE_INPUT_ROW = "flex items-center gap-1.25";
const WFM_AE_INPUT    = "w-20 bg-background border border-border rounded-6 text-foreground text-12 px-1.5 py-1 outline-none focus:border-orokin/60";
const WFM_PLAT        = "text-11 text-ducat shrink-0";
const WFM_AE_ERROR    = "text-11 text-danger pt-0.5";
const WFM_AE_FOOTER   = "flex gap-1.5 px-3.5 py-2.5 border-t border-border justify-end";
const WFM_CLEAR       = "bg-transparent border-0 text-muted text-11 cursor-pointer self-end pb-1 underline hover:text-danger";
const WFM_WHISPER     = "orokin-card shrink-0 px-3 py-2.5 flex flex-col gap-1.5";
const WFM_W_HEADER    = "flex justify-between items-center";
const WFM_W_FROM      = "text-13 font-bold text-foreground";
const WFM_W_TIME      = "text-10 text-muted";
const WFM_W_SUMMARY   = "text-12 text-muted";
const WFM_W_ITEM      = "text-foreground font-semibold";
const WFM_W_PRICE     = "text-ducat";
const WFM_W_DIR       = "text-10 text-muted";
const WFM_W_ACTIONS   = "flex gap-1.25 flex-wrap";

// ── Login panel ───────────────────────────────────────────────────────────────

function LoginPanel({ onLogin }: { onLogin: (u: string) => void }) {
  const [email, setEmail]       = useState("");
  const [password, setPassword] = useState("");
  const [remember, setRemember] = useState(true);
  const [loading, setLoading]   = useState(false);
  const [error, setError]       = useState("");

  const submit = async () => {
    if (!email || !password) return;
    setLoading(true); setError("");
    try {
      const username = await invoke<string>("wfm_login", { email, password });
      if (remember) {
        const tokenJson = await invoke<string | null>("wfm_get_jwt").catch(() => null);
        if (tokenJson) invoke("wfm_save_credentials", { email, token: tokenJson } satisfies WfmSaveCredentialsArgs).catch(() => {});
      }
      onLogin(username);
    } catch (e) { setError(String(e)); setLoading(false); }
  };

  return (
    <div className={WFM_LOGIN_WRAP}>
      <div className={WFM_LOGIN_CARD}>
        <div className={WFM_LOGIN_TITLE}>warframe.market hesabını bağla</div>
        <p className={WFM_LOGIN_DESC}>İlanlarını görmek ve canlı satış için giriş yap. Şifren yalnızca warframe.market'e gönderilir, bu programda saklanmaz.</p>

        <div className={WFM_FIELD}>
          <label className={WFM_FIELD_LABEL}>E-posta</label>
          <input className={WFM_INPUT} type="email" value={email} onChange={e => setEmail(e.target.value)}
            onKeyDown={e => e.key === "Enter" && submit()} autoComplete="email" />
        </div>
        <div className={WFM_FIELD}>
          <label className={WFM_FIELD_LABEL}>Şifre</label>
          <input className={WFM_INPUT} type="password" value={password} onChange={e => setPassword(e.target.value)}
            onKeyDown={e => e.key === "Enter" && submit()} />
        </div>
        {error && <div className={WFM_ERROR}>{error}</div>}
        <label className={WFM_REMEMBER}>
          <input type="checkbox" checked={remember} onChange={e => setRemember(e.target.checked)} />
          Beni hatırla (yalnızca oturum anahtarı saklanır)
        </label>
        <button className={WFM_BTN_PRIMARY} onClick={submit} disabled={loading || !email || !password}>
          {loading ? "Giriş yapılıyor…" : "Giriş yap"}
        </button>

        <p className={WFM_ALT_NOTE}>
          Siteye Steam, Xbox, Discord ya da GitHub ile mi giriyorsun? Önce{" "}
          {/* Not a link: the app may not open addresses. One click selects it for copying. */}
          <span className={WFM_ALT_LINK}>warframe.market/settings/account</span>{" "}
          sayfasındaki <strong>Create credentials</strong> bölümünden bir e-posta ve şifre oluştur, sonra onlarla gir.
        </p>
      </div>
    </div>
  );
}

// ── Listings panel ────────────────────────────────────────────────────────────

function orderName(o: WfmManagedOrder, itemIdMap: Map<string, string>): string {
  return (
    o.item?.i18n?.en?.name
    ?? o.item?.en?.item_name
    ?? o.item?.urlName
    ?? o.item?.url_name
    ?? (o.item?.slug ? (o.item.slug as string).replace(/_/g, ' ').replace(/\b\w/g, (c: string) => c.toUpperCase()) : null)
    ?? ((o as unknown as Record<string, unknown>).itemId ? itemIdMap.get((o as unknown as Record<string, unknown>).itemId as string) : null)
    ?? "—"
  );
}

/** An order with its display name, worked out once per render. */
type OrderRow = { order: WfmManagedOrder; name: string };

function isRivenOrder({ order, name }: OrderRow): boolean {
  const url = (order.item?.urlName ?? order.item?.url_name ?? order.item?.slug ?? "").toLowerCase();
  return url.includes("riven") || name.toLowerCase().includes("riven");
}

function AuctionEditPopup({ auction, onSave, onClose }: {
  auction: WfmAuction;
  onSave: (id: string, start: number, buyout: number | null, visible: boolean, newIsDirect: boolean) => Promise<void>;
  onClose: () => void;
}) {
  const weaponName = auction.item.weapon_url_name.replace(/_/g, " ").replace(/\b\w/g, c => c.toUpperCase());
  const modName    = auction.item.name ? auction.item.name.charAt(0).toUpperCase() + auction.item.name.slice(1) : "";

  const [isDirect, setIsDirect]       = useState(auction.is_direct_sell);
  const [price, setPrice]             = useState(auction.buyout_price ?? auction.starting_price);
  const [startPrice, setStartPrice]   = useState(auction.starting_price);
  const [buyoutPrice, setBuyoutPrice] = useState(auction.buyout_price != null ? String(auction.buyout_price) : "");
  const [visible, setVisible]         = useState(auction.visible);
  const [busy, setBusy]               = useState(false);
  const [error, setError]             = useState("");

  const switchType = (newDirect: boolean) => {
    if (newDirect) {
      setPrice(auction.buyout_price ?? auction.starting_price);
    } else {
      setStartPrice(auction.starting_price);
      setBuyoutPrice(auction.buyout_price != null ? String(auction.buyout_price) : "");
    }
    setIsDirect(newDirect);
  };

  const save = async () => {
    setBusy(true); setError("");
    try {
      if (isDirect) {
        const p = Math.max(1, Math.round(price));
        await onSave(auction.id, p, p, visible, true);
      } else {
        const start  = Math.max(1, Math.round(startPrice));
        const buyout = buyoutPrice.trim() === "" ? null : Math.max(1, Math.round(+buyoutPrice));
        await onSave(auction.id, start, buyout, visible, false);
      }
    } catch (e) { setError(String(e)); setBusy(false); }
  };

  const typeChanged = isDirect !== auction.is_direct_sell;

  return (
    <div className={WFM_AE_OVERLAY} onClick={onClose}>
      <div className={WFM_AE_CARD} onClick={e => e.stopPropagation()}>
        <div className={WFM_AE_HEADER}>
          <span className={WFM_AE_TITLE}>
            {weaponName}{modName && <em className={WFM_RIVEN_MOD}> {modName}</em>}
          </span>
          <button className={`${WFM_LOGOUT} text-lg`} onClick={onClose}>×</button>
        </div>
        <div className={WFM_AE_BODY}>
          <div className={WFM_AE_FIELD}>
            <label className={WFM_AE_LABEL}>İlan türü</label>
            <div className={WFM_AE_VIS_ROW}>
              <button className={isDirect ? WFM_SM_OFF : WFM_VIS_ON} onClick={() => switchType(false)}>Açık artırma</button>
              <button className={isDirect ? WFM_VIS_ON : WFM_SM_OFF} onClick={() => switchType(true)}>Doğrudan satış</button>
            </div>
            {typeChanged && (
              <span className={WFM_AE_TYPE_WARN}>
                ⚠ Tür değiştirmek ilanı silip yeniden oluşturur; WFM istek sınırları nedeniyle 20 sn sürebilir
              </span>
            )}
          </div>

          {isDirect ? (
            <div className={WFM_AE_FIELD}>
              <label className={WFM_AE_LABEL}>Fiyat</label>
              <div className={WFM_AE_INPUT_ROW}>
                <input type="number" min={1} className={WFM_AE_INPUT} value={price}
                  onChange={e => setPrice(+e.target.value)} />
                <span className={WFM_PLAT}>p</span>
              </div>
            </div>
          ) : (
            <>
              <div className={WFM_AE_FIELD}>
                <label className={WFM_AE_LABEL}>Başlangıç fiyatı</label>
                <div className={WFM_AE_INPUT_ROW}>
                  <input type="number" min={1} className={WFM_AE_INPUT} value={startPrice}
                    onChange={e => setStartPrice(+e.target.value)} />
                  <span className={WFM_PLAT}>p</span>
                </div>
              </div>
              <div className={WFM_AE_FIELD}>
                <label className={WFM_AE_LABEL}>Hemen alım fiyatı</label>
                <div className={WFM_AE_INPUT_ROW}>
                  <input type="number" min={1} placeholder="yok" className={WFM_AE_INPUT} value={buyoutPrice}
                    onChange={e => setBuyoutPrice(e.target.value)} />
                  <span className={WFM_PLAT}>p</span>
                  <span className={WFM_AE_HINT}>boş = hemen alım yok</span>
                </div>
              </div>
            </>
          )}

          <div className={WFM_AE_FIELD}>
            <label className={WFM_AE_LABEL}>Görünürlük</label>
            <div className={WFM_AE_VIS_ROW}>
              <button className={visible ? WFM_VIS_ON : WFM_SM_OFF} onClick={() => setVisible(true)}>Görünür</button>
              <button className={visible ? WFM_SM_OFF : WFM_VIS_ON} onClick={() => setVisible(false)}>Gizli</button>
            </div>
          </div>
          {error && <div className={WFM_AE_ERROR}>{error}</div>}
        </div>
        <div className={WFM_AE_FOOTER}>
          <button className={WFM_SM_SAVE} onClick={save} disabled={busy}>{busy ? "Kaydediliyor…" : "Kaydet"}</button>
          <button className={WFM_SM_OFF} onClick={onClose}>Vazgeç</button>
        </div>
      </div>
    </div>
  );
}

function RivensSection({ rivenOrders, onEditOrder, onDeleteOrder, onToggleOrderVisible, onBulkOrdersVisible }: {
  rivenOrders: OrderRow[];
  onEditOrder: (row: OrderRow) => void;
  onDeleteOrder: (id: string) => void;
  onToggleOrderVisible: (o: WfmManagedOrder) => void;
  onBulkOrdersVisible: (vis: boolean) => Promise<void>;
}) {
  const [auctions, setAuctions] = useState<WfmAuction[]>([]);
  const [busy, setBusy] = useState(false);
  const [editingAuction, setEditingAuction] = useState<WfmAuction | null>(null);

  // Fetched on opening, on ↻ and after our own changes only: the auction
  // endpoints allow 10 requests a minute.
  const load = useMemo(() => coalesce(async () => {
    setBusy(true);
    try {
      const res = await invokeWfm<{ payload?: { auctions?: WfmAuction[] } }>("wfm_get_my_riven_auctions");
      const list = (res?.payload?.auctions ?? []).filter((a: WfmAuction) => !a.is_closed);
      setAuctions([...list].sort((a, b) => (b.visible ? 1 : 0) - (a.visible ? 1 : 0)));
    } catch {}
    setBusy(false);
  }), []);

  useEffect(() => { load(); }, [load]);

  const toggleAuctionVisible = (id: string, currentlyVisible: boolean) => {
    invoke("wfm_set_auction_visible", { auctionId: id, visible: !currentlyVisible } satisfies WfmSetAuctionVisibleArgs)
      .then(() => load())
      .catch((e: unknown) => alert(String(e)));
  };

  const deleteAuction = (id: string) => {
    invoke("wfm_delete_auction", { auctionId: id })
      .then(() => load())
      .catch((e: unknown) => alert(String(e)));
  };

  const setAllAuctionsVisible = async (visible: boolean) => {
    await Promise.all(auctions.map(a =>
      invoke("wfm_set_auction_visible", { auctionId: a.id, visible } satisfies WfmSetAuctionVisibleArgs).catch(() => {})
    ));
    load();
  };

  const setAllVisible = async (vis: boolean) => {
    await Promise.all([onBulkOrdersVisible(vis), setAllAuctionsVisible(vis)]);
  };

  const saveAuctionEdit = async (id: string, start: number, buyout: number | null, visible: boolean, newIsDirect: boolean) => {
    const original = auctions.find(a => a.id === id);
    if (!original) throw new Error("Açık artırma bulunamadı");
    if (newIsDirect !== original.is_direct_sell) {
      // Server-side: fetch full detail → delete → recreate with new type.
      // This guarantees all riven fields (attributes, polarity, etc.) are complete.
      // 3 rate-limited API calls: may take up to ~20 s if the limit is near.
      try {
        await invokeWfm("wfm_switch_riven_type", {
          auctionId:        id,
          newIsDirectSell:  newIsDirect,
          startingPrice:    start,
          buyoutPrice:      newIsDirect ? start : (buyout ?? null),
          visible,
        });
      } catch (e) {
        // A rejected switch still replaces the listing, under a new id.
        load();
        throw e;
      }
    } else {
      await invokeWfm("wfm_update_auction", {
        auctionId: id, startingPrice: start, buyoutPrice: buyout ?? null, visible,
      });
    }
    setEditingAuction(null);
    // Small delay: WFM may not reflect the new listing immediately.
    await new Promise(r => setTimeout(r, 1500));
    load();
  };

  const openAuctionEdit = (a: WfmAuction) => setEditingAuction(a);

  const totalCount = rivenOrders.length + auctions.length;

  return (
    <div className="mt-4">
      <div className={`${WFM_SECTION_LABEL} ${WFM_SECTION_ROW}`}>
        <span>Riven İlanları ({totalCount})</span>
        <button className={WFM_REFRESH} onClick={load} title="Yenile" disabled={busy}>↻</button>
        {totalCount > 0 && <>
          <button className={WFM_BULK_SHOW} onClick={() => setAllVisible(true)} title="Tüm riven ilanlarını görünür yap">Tümünü Göster</button>
          <button className={WFM_BULK_HIDE} onClick={() => setAllVisible(false)} title="Tüm riven ilanlarını gizle">Tümünü Gizle</button>
        </>}
      </div>
      {busy && totalCount === 0 ? (
        <div className={WFM_EMPTY}>Yükleniyor…</div>
      ) : totalCount === 0 ? (
        <div className={WFM_EMPTY}>Aktif riven ilanı yok.</div>
      ) : (
        <div className={WFM_ORDERS}>
          {rivenOrders.map(({ order: o, name }) => (
            <div key={o.id} className={`${WFM_ORDER_ROW}${o.visible ? "" : " opacity-50"}`}>
              <button
                className={WFM_VIS_BTN}
                title={o.visible ? "Görünür — gizlemek için tıkla" : "Gizli — göstermek için tıkla"}
                onClick={() => onToggleOrderVisible(o)}>
                {o.visible ? "👁" : "🚫"}
              </button>
              <span className={WFM_TYPES[o.type]}>{o.type === "sell" ? "Satış" : "Alış"}</span>
              <span className={WFM_ORDER_NAME}>{name}</span>
              <span className={WFM_ORDER_PRICE}>{fmt(o.platinum)}p</span>
              <span className={WFM_ORDER_QTY}>×{o.quantity}</span>
              <button className={WFM_SM_OFF} onClick={() => onEditOrder({ order: o, name })}>Düzenle</button>
              <button className={WFM_SM_DEL} onClick={() => onDeleteOrder(o.id)} title="Sil" aria-label="Sil">✕</button>
            </div>
          ))}
          {auctions.map(a => {
            const weaponName = a.item.weapon_url_name.replace(/_/g, " ").replace(/\b\w/g, (c: string) => c.toUpperCase());
            const modName = a.item.name ? a.item.name.charAt(0).toUpperCase() + a.item.name.slice(1) : "";
            return (
              <div key={a.id} className={`${WFM_ORDER_ROW}${a.visible ? "" : " opacity-50"}`}>
                <button
                  className={WFM_VIS_BTN}
                  title={a.visible ? "Görünür — gizlemek için tıkla" : "Gizli — göstermek için tıkla"}
                  onClick={() => toggleAuctionVisible(a.id, a.visible)}>
                  {a.visible ? "👁" : "🚫"}
                </button>
                <span className={a.is_direct_sell ? WFM_TYPES.direct : WFM_TYPES.auction}>
                  {a.is_direct_sell ? "Doğrudan" : "Açık artırma"}
                </span>
                <span className={WFM_ORDER_NAME}>
                  {weaponName}{modName && <em className={WFM_RIVEN_MOD}> {modName}</em>}
                </span>
                <span className={WFM_ORDER_PRICE}>
                  {a.is_direct_sell ? (a.buyout_price ?? a.starting_price) : a.starting_price}p
                </span>
                {!a.is_direct_sell && (
                  <span className={WFM_BUYOUT}>
                    {a.buyout_price != null ? `Hemen al: ${a.buyout_price}p` : "Hemen al: —"}
                  </span>
                )}
                {!a.is_direct_sell && (
                  <span className={WFM_ORDER_QTY}>
                    {a.bids ?? 0} teklif
                  </span>
                )}
                <button className={WFM_SM_OFF} onClick={() => openAuctionEdit(a)}>Düzenle</button>
                <button className={WFM_SM_DEL} onClick={() => deleteAuction(a.id)} title="Sil" aria-label="Sil">✕</button>
              </div>
            );
          })}
        </div>
      )}
      {editingAuction && (
        <AuctionEditPopup
          auction={editingAuction}
          onSave={saveAuctionEdit}
          onClose={() => setEditingAuction(null)}
        />
      )}
    </div>
  );
}

function ListingsPanel({ itemIdMap, wfmItems, imageMap, refreshKey }: {
  itemIdMap: Map<string, string>; wfmItems: WfmItem[]; imageMap: Map<string, string>;
  refreshKey: number;
}) {
  const [orders, setOrders] = useState<{ sell: WfmManagedOrder[]; buy: WfmManagedOrder[] }>({ sell: [], buy: [] });
  const [loading, setLoading] = useState(true);
  const [search, setSearch]   = useState("");
  const [editing, setEditing] = useState<{ id: string; urlName: string; name: string; imageName?: string; rank?: number; subtype?: string; perTrade?: number; pt: number; qty: number; visible: boolean } | null>(null);

  const nameToUrl = useMemo(() =>
    new Map(wfmItems.map(i => [i.item_name.toLowerCase(), i.url_name])),
    [wfmItems]
  );

  const loadOrders = useMemo(() => coalesce(async () => {
    setLoading(true);
    try {
      const all = await invokeWfm<WfmManagedOrder[]>("wfm_get_orders");
      setOrders({
        sell: (all ?? []).filter(o => o.type === "sell"),
        buy:  (all ?? []).filter(o => o.type === "buy"),
      });
    } catch {}
    setLoading(false);
  }), []);

  // The seller changed something on WFM; stale rows would be written back by the buttons below.
  useEffect(() => { loadOrders(); }, [loadOrders, refreshKey]);

  const deleteOrder = async (id: string) => {
    await invokeWfm("wfm_delete_order", { orderId: id }).catch(() => {});
    loadOrders();
  };

  const toggleOrderVisible = async (o: WfmManagedOrder) => {
    const cur = orders.sell.find(x => x.id === o.id) ?? orders.buy.find(x => x.id === o.id);
    if (!cur) return;
    await invokeWfm("wfm_update_order", { orderId: o.id, platinum: cur.platinum, quantity: cur.quantity, visible: !cur.visible } satisfies WfmUpdateOrderArgs).catch(() => {});
    loadOrders();
  };

  const setAllOrdersVisible = async (vis: boolean) => {
    const all = [...orders.sell, ...orders.buy];
    await Promise.all(all.map(o =>
      invokeWfm("wfm_update_order", { orderId: o.id, platinum: o.platinum, quantity: o.quantity, visible: vis } satisfies WfmUpdateOrderArgs).catch(() => {})
    ));
    loadOrders();
  };

  const saveEdit = async () => {
    if (!editing) return;
    await invokeWfm("wfm_update_order", { orderId: editing.id, platinum: editing.pt, quantity: editing.qty, visible: editing.visible } satisfies WfmUpdateOrderArgs).catch(() => {});
    setEditing(null);
    loadOrders();
  };

  const startEdit = ({ order: o, name }: OrderRow) => {
    const urlName = nameToUrl.get(name.toLowerCase())
      ?? o.item?.slug ?? o.item?.urlName ?? o.item?.url_name ?? "";
    const imageName = imageMap.get(name.toLowerCase());
    setEditing({ id: o.id, urlName, name, imageName, rank: o.rank, subtype: o.subtype, perTrade: o.perTrade,pt: o.platinum, qty: o.quantity, visible: o.visible });
  };

  const rows: OrderRow[] = [...orders.sell, ...orders.buy].map(order => ({ order, name: orderName(order, itemIdMap) }));
  const rivenOrders: OrderRow[] = [];
  const nonRivenOrders: OrderRow[] = [];
  for (const row of rows) (isRivenOrder(row) ? rivenOrders : nonRivenOrders).push(row);
  const q = search.trim().toLowerCase();
  const visibleOrders = q ? nonRivenOrders.filter(row => row.name.toLowerCase().includes(q)) : nonRivenOrders;

  const bulkRivenOrdersVisible = async (vis: boolean) => {
    await Promise.all(rivenOrders.map(({ order: o }) =>
      invokeWfm("wfm_update_order", { orderId: o.id, platinum: o.platinum, quantity: o.quantity, visible: vis } satisfies WfmUpdateOrderArgs).catch(() => {})
    ));
    loadOrders();
  };

  return (
    <div className={WFM_PANEL}>
      <div className={`${WFM_SECTION_LABEL} ${WFM_SECTION_ROW}`}>
        <span>Aktif İlanlar ({nonRivenOrders.length})</span>
        <button className={WFM_REFRESH} onClick={loadOrders} title="Yenile">↻</button>
        {nonRivenOrders.length > 0 && <>
          <button className={WFM_BULK_SHOW} onClick={() => setAllOrdersVisible(true)} title="Tüm ilanları görünür yap">Tümünü Göster</button>
          <button className={WFM_BULK_HIDE} onClick={() => setAllOrdersVisible(false)} title="Tüm ilanları gizle">Tümünü Gizle</button>
        </>}
      </div>
      <input
        className={WFM_SEARCH}
        type="text"
        placeholder="İlanlarda ara…"
        value={search}
        onChange={e => setSearch(e.target.value)}
      />
      {loading ? <div className={WFM_EMPTY}>Yükleniyor…</div> :
       visibleOrders.length === 0 ? <div className={WFM_EMPTY}>{q ? "Eşleşen ilan yok." : "Aktif ilan yok."}</div> :
       <div className={WFM_ORDERS}>
         {visibleOrders.map(({ order: o, name }) => (
           <div key={o.id} className={`${WFM_ORDER_ROW}${o.visible ? "" : " opacity-50"}`}>
             <button
               className={WFM_VIS_BTN}
               title={o.visible ? "Görünür — gizlemek için tıkla" : "Gizli — göstermek için tıkla"}
               onClick={() => toggleOrderVisible(o)}>
               {o.visible ? "👁" : "🚫"}
             </button>
             <span className={WFM_TYPES[o.type]}>{o.type === "sell" ? "Satış" : "Alış"}</span>
             <span className={WFM_ORDER_NAME}>{name}</span>
             <span className={WFM_ORDER_PRICE}>{fmt(o.platinum)}p</span>
             <span className={WFM_ORDER_QTY}>×{o.quantity}</span>
             <button className={WFM_SM_OFF} onClick={() => startEdit({ order: o, name })}>Düzenle</button>
             <button className={WFM_SM_DEL} onClick={() => deleteOrder(o.id)} title="Sil" aria-label="Sil">✕</button>
           </div>
         ))}
       </div>
      }
      {editing && editing.urlName && (
        <ItemMarketPopup
          urlName={editing.urlName}
          displayName={editing.name}
          imageName={editing.imageName}
          prefillModRank={editing.rank}
          prefillSubtype={editing.subtype}
          onClose={() => setEditing(null)}
          isLoggedIn={true}
          editMode={{
            pt: editing.pt, qty: editing.qty, visible: editing.visible, perTrade: editing.perTrade,
            onPtChange: v => setEditing(e => e && { ...e, pt: v }),
            onQtyChange: v => setEditing(e => e && { ...e, qty: v }),
            onVisibleChange: v => setEditing(e => e && { ...e, visible: v }),
            onSave: saveEdit,
          }}
        />
      )}
      <RivensSection
        rivenOrders={rivenOrders}
        onEditOrder={startEdit}
        onDeleteOrder={deleteOrder}
        onToggleOrderVisible={toggleOrderVisible}
        onBulkOrdersVisible={bulkRivenOrdersVisible}
      />
    </div>
  );
}

// ── Messages panel ────────────────────────────────────────────────────────────

function MessagesPanel() {
  const [whispers, setWhispers] = useState<WfmWhisper[]>([]);
  const [copied, setCopied]     = useState<string | null>(null);
  const bottomRef               = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const unlisten = listen<WfmWhisper>(TAURI_EVENTS.WFM_WHISPER, e => {
      setWhispers(prev => appendWhisper(prev, e.payload));
    });
    return () => { unlisten.then(fn => fn()); };
  }, []);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [whispers]);

  const copyInvite = (from: string) => {
    const msg = `/w ${from} Hi! I'm online, come to my orbiter.`;
    navigator.clipboard.writeText(msg).then(() => {
      setCopied(from);
      setTimeout(() => setCopied(null), 2000);
    });
  };

  // Local player sold `item` to `from` (local player sent a "want to sell" whisper).
  const copySold = (from: string, item?: string) => {
    const msg = item
      ? `/w ${from} ${item} sold! Thank you.`
      : `/w ${from} Sold! Thank you.`;
    navigator.clipboard.writeText(msg);
    setWhispers(prev => prev.filter(w => w.from !== from));
  };

  // Local player bought `item` from `from` (local player sent a "want to buy" whisper).
  const copyBought = (from: string, item?: string) => {
    const msg = item
      ? `/w ${from} Got it, thanks!`
      : `/w ${from} Thank you!`;
    navigator.clipboard.writeText(msg);
    setWhispers(prev => prev.filter(w => w.from !== from));
  };

  return (
    <div className={WFM_PANEL}>
      {whispers.length === 0 ? (
        <div className={WFM_EMPTY}>
          <div>Henüz takas mesajı yok.</div>
          <div className="mt-1 text-11 text-muted">
            Biri sana warframe.market takas teklifi fısıldadığında burada görünür.
          </div>
        </div>
      ) : (
        <>
          <button className={WFM_CLEAR} onClick={() => setWhispers([])}>Tümünü temizle</button>
          {whispers.map((w, i) => (
            <div key={i} className={WFM_WHISPER}>
              <div className={WFM_W_HEADER}>
                <span className={WFM_W_FROM}>{w.from}</span>
                <span className="flex items-center gap-1.5">
                  <span className={WFM_W_DIR}>{w.incoming ? "↙ gelen" : "↗ giden"}</span>
                  <span className={WFM_W_TIME}>{w.timestamp}</span>
                </span>
              </div>
              {w.item && (
                <div className={WFM_W_SUMMARY}>
                  {w.direction === "sell" ? "Satış" : "Alış"}: <span className={WFM_W_ITEM}>{w.item}</span>
                  {w.price && <span className={WFM_W_PRICE}> · {fmt(w.price)}p</span>}
                </div>
              )}
                <div className={WFM_W_ACTIONS}>
                  <button className={WFM_SM_INVITE} onClick={() => copyInvite(w.from)}>
                    {copied === w.from ? "✓ Kopyalandı!" : "📋 Daveti kopyala"}
                  </button>
                  {w.direction === "sell" ? (
                    <button className={WFM_SM_SAVE} onClick={() => copySold(w.from, w.item)}>
                      ✓ Satıldı
                    </button>
                  ) : (
                    <button className={WFM_SM_SAVE} onClick={() => copyBought(w.from, w.item)}>
                      ✓ Alındı
                    </button>
                  )}
                  <button className={WFM_SM_OFF} onClick={() => setWhispers(prev => prev.filter((_, j) => j !== i))}>
                    Yoksay
                  </button>
                </div>
            </div>
          ))}
          <div ref={bottomRef} />
        </>
      )}
    </div>
  );
}

// ── Main export ───────────────────────────────────────────────────────────────

function WfmTrading({ wfmItems, imageMap, onNewWhisper, onLoginChange, refreshKey, autoStatus, windowHidden }: Props) {
  const [tab, setTab]           = useState<"listings" | "messages">("listings");
  const [username, setUsername]         = useState<string | null>(null);
  const [checking, setChecking]         = useState(true);
  const [unread, setUnread]             = useState(0);
  const [wfmStatus, setWfmStatus]       = useState<"online" | "ingame" | "invisible" | "offline">("offline");
  const [statusOpen, setStatusOpen]     = useState(false);
  const statusMenuRef                   = useRef<HTMLDivElement>(null);
  useClickOutside(statusMenuRef, () => setStatusOpen(false), statusOpen);
  const [statusBusy, setStatusBusy]     = useState(false);
  const [statusError, setStatusError]   = useState("");
  // The status the user actually wants — used to auto-reapply when WFM drops us to offline
  const targetStatusRef  = useRef<"online" | "ingame" | "invisible" | null>(null);
  const reconnectingRef  = useRef(false);

  const autoStatusRef = useRef(autoStatus);
  useEffect(() => { autoStatusRef.current = autoStatus; }, [autoStatus]);

  const syncStatus = () => {
    invoke<string>("wfm_fetch_status")
      .then(async (s) => {
        if (s !== "online" && s !== "ingame" && s !== "invisible" && s !== "offline") return;
        if (s === "offline" && !autoStatusRef.current && targetStatusRef.current && !reconnectingRef.current) {
          // WFM dropped our status — silently reapply the last known target
          reconnectingRef.current = true;
          try {
            await invoke(TAURI_COMMANDS.WFM_SET_STATUS, { status: targetStatusRef.current });
            setWfmStatus(targetStatusRef.current);
          } catch {
            setWfmStatus("offline");
          }
          reconnectingRef.current = false;
        } else {
          setWfmStatus(s);
        }
      })
      .catch(() => {});
  };

  // On mount: restore existing Rust session OR try saved credentials.
  // Both paths return [username, status] — dots update with no extra network call.
  useEffect(() => {
    (async () => {
      let resolvedUser: string | null = null;

      const existing = await invoke<WfmSession | null>(TAURI_COMMANDS.WFM_GET_SESSION).catch(() => null);
      if (existing) {
        [resolvedUser] = existing;
      } else {
        const creds = await invoke<WfmCredentials | null>(TAURI_COMMANDS.WFM_LOAD_CREDENTIALS).catch(() => null);
        if (creds) {
          try {
            [resolvedUser] = await invoke<WfmSession>(TAURI_COMMANDS.WFM_SET_JWT, { jwt: creds[1] });
            // Re-save with any newly-fetched CSRF token so it persists across
            // restarts, under the same email it was stored with. Failing here
            // is not worth reporting: nobody asked for it, and the token
            // already on disk still works.
            const tokenJson = await invoke<string | null>("wfm_get_jwt").catch(() => null);
            if (tokenJson) await invoke("wfm_save_credentials", { email: creds[0], token: tokenJson } satisfies WfmSaveCredentialsArgs).catch(() => {});
          } catch { /* token expired — show login form */ }
        }
      }

      if (resolvedUser) {
        setUsername(resolvedUser);
        if (existing) {
          // Returning to the tab — restore the cached status (already updated by wfm_set_status).
          // Avoids an HTTP round-trip and the brief "nothing selected" flash from an async fetch.
          const cachedStatus = existing[1] as "online" | "ingame" | "invisible" | "offline";
          if (cachedStatus === "online" || cachedStatus === "ingame" || cachedStatus === "invisible") {
            setWfmStatus(cachedStatus);
            targetStatusRef.current = cachedStatus;
          }
        } else {
          // Fresh session start — default to invisible so the user controls when they appear.
          setWfmStatus("invisible");
          targetStatusRef.current = "invisible";
          await invoke(TAURI_COMMANDS.WFM_SET_STATUS, { status: "invisible" }).catch(() => {});
        }
        // Last: the seller may go live on this and set the status itself.
        onLoginChange(resolvedUser);
      }
      setChecking(false);
    })();
  }, []); // eslint-disable-line

  // Poll every 2 minutes — WFM can drop status to offline; syncStatus auto-reapplies.
  // Not while hidden: then it checks once as soon as the window is back.
  useActiveInterval(syncStatus, 2 * 60 * 1000, !windowHidden, username !== null);

  // Listen for whispers to increment badge
  useEffect(() => {
    const unlisten = listen(TAURI_EVENTS.WFM_WHISPER, () => {
      if (tab !== "messages") {
        setUnread(n => n + 1);
        onNewWhisper();
      }
    });
    return () => { unlisten.then(fn => fn()); };
  }, [tab, onNewWhisper]);

  const itemIdMap = useMemo(() => new Map(wfmItems.map(i => [i.id, i.item_name])), [wfmItems]);

  const switchToMessages = () => { setTab("messages"); setUnread(0); };

  const logout = () => {
    invoke("wfm_logout").catch(() => {});
    setUsername(null);
    onLoginChange(null);
  };

  if (checking) {
    return <div className={WFM_LOGIN_WRAP}><div className="mt-10">warframe.market'e bağlanılıyor…</div></div>;
  }

  if (!username) {
    return <LoginPanel onLogin={u => { setUsername(u); onLoginChange(u); }} />;
  }

  return (
    <div className={WFM_TRADING}>
      <div className={WFM_HEADER}>
        <div className={WFM_TABS}>
          <button className={tab === "listings" ? WFM_TAB_ON : WFM_TAB} onClick={() => setTab("listings")}>İlanlar</button>
          <button className={tab === "messages" ? WFM_TAB_ON : WFM_TAB} onClick={switchToMessages}>
            Mesajlar {unread > 0 && <span className={WFM_BADGE}>{unread}</span>}
          </button>
        </div>
        <div className={WFM_SESSION}>
          <div className={WFM_STATUS_WRAP} ref={statusMenuRef}>
            <button
              className={WFM_STATUS_BTN}
              disabled={statusBusy}
              aria-expanded={statusOpen}
              title={wfmStatus === "offline"
                ? "WFM seni çevrimdışı yaptı. Otomatik yeniden bağlanılıyor; durumu elle seçmek için tıkla."
                : `Durum: ${WFM_STATUS_META[wfmStatus].label}. Değiştirmek için tıkla.`}
              onClick={() => setStatusOpen(o => !o)}
            >
              <span className={`${WFM_STATUS_DOT} ${wfmStatus === "offline" ? "bg-muted/40" : WFM_STATUS_META[wfmStatus].dot}`} />
              {wfmStatus === "offline" ? "Çevrimdışı" :WFM_STATUS_META[wfmStatus].label}
              <span className="text-muted">▾</span>
            </button>
            {statusOpen && (
              <div className={WFM_STATUS_MENU}>
                {(["online", "ingame", "invisible"] as const).map(s => (
                  <button key={s} disabled={statusBusy}
                    className={WFM_STATUS_ITEM}
                    onClick={async () => {
                      setStatusOpen(false);
                      setStatusBusy(true); setStatusError("");
                      try {
                        await invoke(TAURI_COMMANDS.WFM_SET_STATUS, { status: s });
                        setWfmStatus(s);
                        targetStatusRef.current = s;
                      } catch (e) { setStatusError(String(e)); }
                      setStatusBusy(false);
                    }}>
                    <span className={`${WFM_STATUS_DOT} ${WFM_STATUS_META[s].dot}`} />
                    <span className={wfmStatus === s ? `font-semibold ${WFM_STATUS_META[s].text}` : ""}>{WFM_STATUS_META[s].label}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
          <span className={WFM_USERNAME}>{username}</span>
          <button className={WFM_LOGOUT} onClick={logout} title="Çıkış yap">⏻</button>
        </div>
      </div>

      {statusError && (
        <div className="border-b border-danger/20 bg-danger/8 px-3 py-1 text-11 text-red">
          {statusError}
        </div>
      )}

      <div className={tab === "listings" ? "contents" : "hidden"}>
        <ListingsPanel itemIdMap={itemIdMap} wfmItems={wfmItems} imageMap={imageMap} refreshKey={refreshKey} />
      </div>
      {/* Stays mounted so whispers are collected while the other tab is open. */}
      <div className={tab === "messages" ? "contents" : "hidden"}>
        <MessagesPanel />
      </div>
    </div>
  );
}

// Every prop is stable between seller snapshots, which re-render `App`.
export default memo(WfmTrading);
