import { useState, useEffect, useLayoutEffect, useRef, useMemo, memo, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import ItemMarketPopup from "./LazyItemMarketPopup";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useClickOutside } from "../shared/useClickOutside";
import { useFlash } from "../shared/useFlash";
import { plural } from "../seller/format";
import { fold } from "../seller/tableLogic";
import { TAURI_COMMANDS, TAURI_EVENTS } from "../constants/tauri";
import type { WfmAuction, WfmItem, WfmManagedOrder, WfmWhisper } from "../types/market";
import type { WfmCredentials, WfmSaveCredentialsArgs, WfmSession, WfmSetAuctionVisibleArgs, WfmUpdateOrderArgs } from "../types/tauri";
import { findItemByName } from "../lib/itemLookup";
import { invokeWfm } from "../lib/wfm";
import { appendWhisper, isUnread } from "./whispers";
import { coalesce } from "./coalesce";
import { afterReprice, auditStatusMeta, bundleSize, isCurrentAudit, needVisibility, summarizeAudit, targetPriceForMode } from "./orderAudit";
import type { OrderAuditItem, RepriceMode } from "./orderAudit";
import { formatQuickPhrase, MAX_QUICK_PHRASES, parseQuickPhrases, QUICK_PHRASES_STORAGE_KEY } from "./quickPhrases";
import type { QuickPhrase } from "./quickPhrases";

// ── Types ─────────────────────────────────────────────────────────────────────

interface Props {
  wfmItems: WfmItem[];
  /** Whether there are messages the player has not seen yet. */
  onUnreadChange: (unread: boolean) => void;
  onLoginChange: (username: string | null) => void;
  /** Bumped whenever a buy or sell order changed, so the orders reload. The
   *  seller never touches riven auctions, so those are left alone. */
  refreshKey: number;
  /** The seller sets the online status itself; do not fight over it. */
  autoStatus: boolean;
  /** Nobody can see the window: the status is not polled until it is back. */
  windowHidden: boolean;
  /** This page is the one on screen. It stays mounted, and collects whispers, while it is not. */
  visible: boolean;
}

function fmt(n: number) { return n.toLocaleString("en-US"); }

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Runs the change for each listing; says how many failed, and why the last one did. */
async function changeAll<T>(listings: T[], change: (listing: T) => Promise<unknown>): Promise<string> {
  const results = await Promise.allSettled(listings.map(change));
  const failed = results.filter(r => r.status === "rejected");
  return failed.length ? `Could not update ${plural(failed.length, "listing")}:${errorText(failed[failed.length - 1].reason)}` : "";
}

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
  online:    { label: "Online",          dot: "bg-success",    text: "text-success" },
  ingame:    { label: "In Game",         dot: "bg-state-void",  text: "text-state-void" },
  invisible: { label: "Invisible",       dot: "bg-muted",       text: "text-muted" },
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
const WFM_SCAN        = `${WFM_BULK} text-info hover:bg-info/12 hover:border-info disabled:opacity-50 disabled:cursor-default`;
const WFM_MODE        = "ml-1 rounded-3 border border-border/50 bg-background px-1 py-0.25 text-9 normal-case tracking-normal text-foreground outline-none cursor-pointer disabled:opacity-50";
const WFM_AUDIT_STRIP = "mb-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 rounded-6 border border-border/50 bg-white/3 px-2 py-1.25 text-11 text-foreground";
// `basis-full` puts it on a second line of its row, so names keep their room.
const WFM_AUDIT_LINE  = "flex basis-full flex-wrap items-center gap-1.5 pl-6 text-11 text-muted";
const WFM_APPLY       = `${WFM_SM_SAVE} disabled:opacity-50 disabled:cursor-default`;
const WFM_QUICK       = "orokin-card shrink-0 flex flex-col gap-1.5 px-3 py-2";
const WFM_QUICK_ROW   = "flex flex-wrap items-center gap-1.25";

// ── Login panel ───────────────────────────────────────────────────────────────

function LoginPanel({ onLogin }: { onLogin: (u: string) => void }) {
  const [email, setEmail]       = useState("");
  const [password, setPassword] = useState("");
  const [remember, setRemember] = useState(true);
  const [loading, setLoading]   = useState(false);
  const [error, setError]       = useState("");

  const submit = async () => {
    // Enter gets here without the button, which is disabled meanwhile.
    if (loading || !email || !password) return;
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
        <div className={WFM_LOGIN_TITLE}>Connect your warframe.market account</div>
        <p className={WFM_LOGIN_DESC}>Sign in to see your listings and sell live. Your password is only sent to warframe.market and is never stored in this app.</p>

        <div className={WFM_FIELD}>
          <label className={WFM_FIELD_LABEL}>Email</label>
          <input className={WFM_INPUT} type="email" value={email} onChange={e => setEmail(e.target.value)}
            onKeyDown={e => e.key === "Enter" && submit()} autoComplete="email" />
        </div>
        <div className={WFM_FIELD}>
          <label className={WFM_FIELD_LABEL}>Password</label>
          <input className={WFM_INPUT} type="password" value={password} onChange={e => setPassword(e.target.value)}
            onKeyDown={e => e.key === "Enter" && submit()} />
        </div>
        {error && <div className={WFM_ERROR}>{error}</div>}
        <label className={WFM_REMEMBER}>
          <input type="checkbox" checked={remember} onChange={e => setRemember(e.target.checked)} />
          Remember me (only the session token is stored)
        </label>
        <button className={WFM_BTN_PRIMARY} onClick={submit} disabled={loading || !email || !password}>
          {loading ? "Signing in…" : "Sign in"}
        </button>

        <p className={WFM_ALT_NOTE}>
          Do you sign in to the site with Steam, Xbox, Discord or GitHub? First go to{" "}
          {/* Not a link: the app may not open addresses. One click selects it for copying. */}
          <span className={WFM_ALT_LINK}>warframe.market/settings/account</span>{" "}
          and set an email and password under <strong>Create credentials</strong>, then sign in with those.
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

  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") close.current(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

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
            <label className={WFM_AE_LABEL}>Listing type</label>
            <div className={WFM_AE_VIS_ROW}>
              <button className={isDirect ? WFM_SM_OFF : WFM_VIS_ON} onClick={() => switchType(false)}>Auction</button>
              <button className={isDirect ? WFM_VIS_ON : WFM_SM_OFF} onClick={() => switchType(true)}>Direct sale</button>
            </div>
            {typeChanged && (
              <span className={WFM_AE_TYPE_WARN}>
                ⚠ Changing the type deletes and recreates the listing; this can take 20 s because of WFM rate limits
              </span>
            )}
          </div>

          {isDirect ? (
            <div className={WFM_AE_FIELD}>
              <label className={WFM_AE_LABEL}>Price</label>
              <div className={WFM_AE_INPUT_ROW}>
                <input type="number" min={1} className={WFM_AE_INPUT} value={price}
                  onChange={e => setPrice(+e.target.value)} />
                <span className={WFM_PLAT}>p</span>
              </div>
            </div>
          ) : (
            <>
              <div className={WFM_AE_FIELD}>
                <label className={WFM_AE_LABEL}>Starting price</label>
                <div className={WFM_AE_INPUT_ROW}>
                  <input type="number" min={1} className={WFM_AE_INPUT} value={startPrice}
                    onChange={e => setStartPrice(+e.target.value)} />
                  <span className={WFM_PLAT}>p</span>
                </div>
              </div>
              <div className={WFM_AE_FIELD}>
                <label className={WFM_AE_LABEL}>Buyout price</label>
                <div className={WFM_AE_INPUT_ROW}>
                  <input type="number" min={1} placeholder="none" className={WFM_AE_INPUT} value={buyoutPrice}
                    onChange={e => setBuyoutPrice(e.target.value)} />
                  <span className={WFM_PLAT}>p</span>
                  <span className={WFM_AE_HINT}>empty = no buyout</span>
                </div>
              </div>
            </>
          )}

          <div className={WFM_AE_FIELD}>
            <label className={WFM_AE_LABEL}>Visibility</label>
            <div className={WFM_AE_VIS_ROW}>
              <button className={visible ? WFM_VIS_ON : WFM_SM_OFF} onClick={() => setVisible(true)}>Visible</button>
              <button className={visible ? WFM_SM_OFF : WFM_VIS_ON} onClick={() => setVisible(false)}>Hidden</button>
            </div>
          </div>
          {error && <div className={WFM_AE_ERROR}>{error}</div>}
        </div>
        <div className={WFM_AE_FOOTER}>
          <button className={WFM_SM_SAVE} onClick={save} disabled={busy}>{busy ? "Saving…" : "Save"}</button>
          <button className={WFM_SM_OFF} onClick={onClose}>Cancel</button>
        </div>
      </div>
    </div>
  );
}

/** What the audit found for one order, with a button that applies its suggestion. */
function AuditLine({ order, audit, mode, selected, busy, onSelect, onApply }: {
  order: WfmManagedOrder;
  audit: OrderAuditItem;
  mode: RepriceMode;
  selected: boolean;
  busy: boolean;
  onSelect: (selected: boolean) => void;
  onApply: () => void;
}) {
  const target = targetPriceForMode(audit, mode);
  const meta = auditStatusMeta(audit.status, audit.orderType);
  const bundle = bundleSize(order);
  return (
    <div className={WFM_AUDIT_LINE}>
      {target != null && (
        <input type="checkbox" checked={selected} disabled={busy} onChange={e => onSelect(e.target.checked)}
          aria-label="Include in the bulk update" title="Include in the bulk update" />
      )}
      <span className={`orokin-badge ${meta.tone}`} title={meta.hint}>{meta.label}</span>
      {audit.bestCompetitor != null && (
        <span className="tabular-nums" title={`${plural(audit.competitorCount, "competing listing")} in game`}>
          competitor: {fmt(audit.bestCompetitor)}p{bundle > 1 && " each"}
        </span>
      )}
      {target != null && (
        <button className={WFM_APPLY} disabled={busy} onClick={onApply}
          title={bundle > 1 ? `Price for a bundle of ${bundle} (${fmt(target)}p each)` : "Update the listing price"}>
          → Set to {fmt(target * bundle)}p
        </button>
      )}
    </div>
  );
}

function RivensSection({ visible, rivenOrders, renderAudit, onEditOrder, onDeleteOrder, onToggleOrderVisible, onBulkOrdersVisible }: {
  /** Nothing is asked for until the listings are first looked at. */
  visible: boolean;
  rivenOrders: OrderRow[];
  renderAudit: (o: WfmManagedOrder) => ReactNode;
  onEditOrder: (row: OrderRow) => void;
  onDeleteOrder: (id: string) => void;
  onToggleOrderVisible: (o: WfmManagedOrder) => void;
  onBulkOrdersVisible: (vis: boolean) => Promise<void>;
}) {
  const [auctions, setAuctions] = useState<WfmAuction[]>([]);
  const [busy, setBusy] = useState(false);
  const [editingAuction, setEditingAuction] = useState<WfmAuction | null>(null);
  const [error, setError] = useState("");
  const wanted = useRef(true);

  // Fetched on opening, on ↻ and after our own changes only: the auction
  // endpoints allow 10 requests a minute.
  const load = useMemo(() => coalesce(async () => {
    setBusy(true);
    try {
      const res = await invokeWfm<{ payload?: { auctions?: WfmAuction[] } }>("wfm_get_my_riven_auctions");
      const list = (res?.payload?.auctions ?? []).filter((a: WfmAuction) => !a.is_closed);
      setAuctions([...list].sort((a, b) => (b.visible ? 1 : 0) - (a.visible ? 1 : 0)));
      setError("");
    } catch (e) {
      wanted.current = true; // Tried again on the next visit.
      setError(`Could not load riven listings: ${errorText(e)}`);
    }
    setBusy(false);
  }), []);

  useEffect(() => {
    if (!visible || !wanted.current) return;
    wanted.current = false;
    load();
  }, [load, visible]);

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
    const failure = await changeAll(needVisibility(auctions, visible), a =>
      invoke("wfm_set_auction_visible", { auctionId: a.id, visible } satisfies WfmSetAuctionVisibleArgs));
    await load();
    if (failure) setError(failure);
  };

  const setAllVisible = async (vis: boolean) => {
    await Promise.all([onBulkOrdersVisible(vis), setAllAuctionsVisible(vis)]);
  };

  const saveAuctionEdit = async (id: string, start: number, buyout: number | null, visible: boolean, newIsDirect: boolean) => {
    const original = auctions.find(a => a.id === id);
    if (!original) throw new Error("Auction not found");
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
    // Up to 20 s have passed: another auction may be open for editing by now.
    setEditingAuction(open => (open?.id === id ? null : open));
    // Small delay: WFM may not reflect the new listing immediately.
    await new Promise(r => setTimeout(r, 1500));
    load();
  };

  const openAuctionEdit = (a: WfmAuction) => setEditingAuction(a);

  const totalCount = rivenOrders.length + auctions.length;

  return (
    <div className="mt-4">
      <div className={`${WFM_SECTION_LABEL} ${WFM_SECTION_ROW}`}>
        <span>Riven Listings ({totalCount})</span>
        <button className={WFM_REFRESH} onClick={load} title="Refresh" disabled={busy}>↻</button>
        {totalCount > 0 && <>
          <button className={WFM_BULK_SHOW} onClick={() => setAllVisible(true)} title="Make all riven listings visible">Show All</button>
          <button className={WFM_BULK_HIDE} onClick={() => setAllVisible(false)} title="Hide all riven listings">Hide All</button>
        </>}
      </div>
      {error && <div className={WFM_ERROR} role="alert">{error}</div>}
      {busy && totalCount === 0 ? (
        <div className={WFM_EMPTY}>Loading…</div>
      ) : totalCount === 0 ? (
        !error && <div className={WFM_EMPTY}>No active riven listings.</div>
      ) : (
        <div className={WFM_ORDERS}>
          {rivenOrders.map(({ order: o, name }) => (
            <div key={o.id} className={`${WFM_ORDER_ROW} flex-wrap${o.visible ? "" : " opacity-50"}`}>
              <button
                className={WFM_VIS_BTN}
                title={o.visible ? "Visible — click to hide" : "Hidden — click to show"}
                onClick={() => onToggleOrderVisible(o)}>
                {o.visible ? "👁" : "🚫"}
              </button>
              <span className={WFM_TYPES[o.type]}>{o.type === "sell" ? "Sell" : "Buy"}</span>
              <span className={WFM_ORDER_NAME}>{name}</span>
              <span className={WFM_ORDER_PRICE}>{fmt(o.platinum)}p</span>
              <span className={WFM_ORDER_QTY}>×{o.quantity}</span>
              <button className={WFM_SM_OFF} onClick={() => onEditOrder({ order: o, name })}>Edit</button>
              <button className={WFM_SM_DEL} onClick={() => onDeleteOrder(o.id)} title="Delete" aria-label="Delete">✕</button>
              {renderAudit(o)}
            </div>
          ))}
          {auctions.map(a => {
            const weaponName = a.item.weapon_url_name.replace(/_/g, " ").replace(/\b\w/g, (c: string) => c.toUpperCase());
            const modName = a.item.name ? a.item.name.charAt(0).toUpperCase() + a.item.name.slice(1) : "";
            return (
              <div key={a.id} className={`${WFM_ORDER_ROW}${a.visible ? "" : " opacity-50"}`}>
                <button
                  className={WFM_VIS_BTN}
                  title={a.visible ? "Visible — click to hide" : "Hidden — click to show"}
                  onClick={() => toggleAuctionVisible(a.id, a.visible)}>
                  {a.visible ? "👁" : "🚫"}
                </button>
                <span className={a.is_direct_sell ? WFM_TYPES.direct : WFM_TYPES.auction}>
                  {a.is_direct_sell ? "Direct" : "Auction"}
                </span>
                <span className={WFM_ORDER_NAME}>
                  {weaponName}{modName && <em className={WFM_RIVEN_MOD}> {modName}</em>}
                </span>
                <span className={WFM_ORDER_PRICE}>
                  {a.is_direct_sell ? (a.buyout_price ?? a.starting_price) : a.starting_price}p
                </span>
                {!a.is_direct_sell && (
                  <span className={WFM_BUYOUT}>
                    {a.buyout_price != null ? `Buyout:${a.buyout_price}p` : "Buyout:—"}
                  </span>
                )}
                {!a.is_direct_sell && (
                  <span className={WFM_ORDER_QTY}>
                    {plural(a.bids ?? 0, "bid")}
                  </span>
                )}
                <button className={WFM_SM_OFF} onClick={() => openAuctionEdit(a)}>Edit</button>
                <button className={WFM_SM_DEL} onClick={() => deleteAuction(a.id)} title="Delete" aria-label="Delete">✕</button>
              </div>
            );
          })}
        </div>
      )}
      {editingAuction && (
        <AuctionEditPopup
          key={editingAuction.id}
          auction={editingAuction}
          onSave={saveAuctionEdit}
          onClose={() => setEditingAuction(null)}
        />
      )}
    </div>
  );
}

const ListingsPanel = memo(function ListingsPanel({ wfmItems, refreshKey, visible }: {
  wfmItems: WfmItem[];
  refreshKey: number;
  /** The listings are on screen. While they are not, a reload waits until they are. */
  visible: boolean;
}) {
  const itemIdMap = useMemo(() => new Map(wfmItems.map(i => [i.id, i.item_name])), [wfmItems]);
  const [orders, setOrders] = useState<{ sell: WfmManagedOrder[]; buy: WfmManagedOrder[] }>({ sell: [], buy: [] });
  const [loading, setLoading] = useState(true);
  const [search, setSearch]   = useState("");
  const [editing, setEditing] = useState<{ id: string; urlName: string; name: string; imageName?: string; rank?: number; subtype?: string; perTrade?: number; pt: number; qty: number; visible: boolean } | null>(null);

  /** The last scan by order id; null before the first one. */
  const [audits, setAudits]     = useState<ReadonlyMap<string, OrderAuditItem> | null>(null);
  const [mode, setMode]         = useState<RepriceMode>("beatBy1");
  /** Orders the user took out of the bulk update. */
  const [skipped, setSkipped]   = useState<ReadonlySet<string>>(new Set());
  const [auditBusy, setAuditBusy] = useState<"scan" | "apply" | null>(null);
  const [auditError, setAuditError] = useState("");
  const [loadError, setLoadError]   = useState("");
  /** Why the last button on a listing did nothing. */
  const [actionError, setActionError] = useState("");
  const [saving, setSaving]       = useState(false);
  const [saveError, setSaveError] = useState("");
  /** The orders as last loaded, for a bulk update that outlives a render. */
  const latestOrders = useRef<WfmManagedOrder[]>([]);
  /** The `refreshKey` the rows are from; null while they have yet to be loaded. */
  const loadedFor = useRef<number | null>(null);

  const loadOrders = useMemo(() => coalesce(async () => {
    setLoading(true);
    try {
      const all = await invokeWfm<WfmManagedOrder[]>("wfm_get_orders");
      latestOrders.current = all ?? [];
      setOrders({
        sell: (all ?? []).filter(o => o.type === "sell"),
        buy:  (all ?? []).filter(o => o.type === "buy"),
      });
      setLoadError("");
    } catch (e) {
      loadedFor.current = null; // Tried again on the next visit.
      setLoadError(`Could not load listings: ${errorText(e)}`);
    }
    setLoading(false);
  }), []);

  // The seller changed something on WFM; stale rows would be written back by the buttons
  // below. A layout effect, so that they are locked before anyone can press one.
  useLayoutEffect(() => {
    if (!visible || loadedFor.current === refreshKey) return;
    loadedFor.current = refreshKey;
    loadOrders();
  }, [loadOrders, refreshKey, visible]);

  /** Make a change, show the listings as they are then, and say so if it failed. */
  const change = async (action: () => Promise<unknown>) => {
    setActionError("");
    try { await action(); } catch (e) { setActionError(`Could not change the listing: ${errorText(e)}`); }
    loadOrders();
  };

  const deleteOrder = (id: string) => change(() => invokeWfm("wfm_delete_order", { orderId: id }));

  const toggleOrderVisible = async (o: WfmManagedOrder) => {
    const cur = orders.sell.find(x => x.id === o.id) ?? orders.buy.find(x => x.id === o.id);
    if (!cur) return;
    await change(() => invokeWfm("wfm_update_order",
      { orderId: o.id, platinum: cur.platinum, quantity: cur.quantity, visible: !cur.visible } satisfies WfmUpdateOrderArgs));
  };

  const setOrdersVisible = async (all: WfmManagedOrder[], vis: boolean) => {
    setActionError(await changeAll(needVisibility(all, vis), o => invokeWfm("wfm_update_order",
      { orderId: o.id, platinum: o.platinum, quantity: o.quantity, visible: vis } satisfies WfmUpdateOrderArgs)));
    loadOrders();
  };

  const saveEdit = async () => {
    if (!editing || saving) return;
    const { id } = editing;
    setSaving(true); setSaveError("");
    try {
      await invokeWfm("wfm_update_order", { orderId: id, platinum: editing.pt, quantity: editing.qty, visible: editing.visible } satisfies WfmUpdateOrderArgs);
      // Another order may have been opened in the meantime.
      setEditing(open => (open?.id === id ? null : open));
    } catch (e) { setSaveError(`Could not save: ${errorText(e)}`); }
    setSaving(false);
    loadOrders();
  };

  const startEdit = ({ order: o, name }: OrderRow) => {
    const known = findItemByName(wfmItems, name);
    const urlName = known?.url_name ?? o.item?.slug ?? o.item?.urlName ?? o.item?.url_name ?? "";
    const imageName = known?.thumb ?? undefined;
    setSaveError("");
    setEditing({ id: o.id, urlName, name, imageName, rank: o.rank, subtype: o.subtype, perTrade: o.perTrade,pt: o.platinum, qty: o.quantity, visible: o.visible });
  };

  const { rows, rivenOrders, nonRivenOrders } = useMemo(() => {
    const rows: OrderRow[] = [...orders.sell, ...orders.buy].map(order => ({ order, name: orderName(order, itemIdMap) }));
    const rivenOrders: OrderRow[] = [];
    const nonRivenOrders: OrderRow[] = [];
    for (const row of rows) (isRivenOrder(row) ? rivenOrders : nonRivenOrders).push(row);
    return { rows, rivenOrders, nonRivenOrders };
  }, [orders, itemIdMap]);
  const q = fold(search.trim());
  const visibleOrders = q ? nonRivenOrders.filter(row => fold(row.name).includes(q)) : nonRivenOrders;

  /** Only reads. Prices change in `reprice`, which nothing but a click calls. */
  const scan = async () => {
    setAuditBusy("scan"); setAuditError("");
    try {
      const items = await invokeWfm<OrderAuditItem[]>("wfm_audit_my_orders");
      setAudits(new Map(items.map(item => [item.orderId, item])));
      setSkipped(new Set());
      // The scan read the orders anew; show the same ones.
      await loadOrders();
    } catch (e) { setAuditError(`Scan failed: ${e instanceof Error ? e.message : e}`); }
    setAuditBusy(null);
  };

  /** Move the given orders to their suggested prices, one after the other. */
  const reprice = async (ids: string[]) => {
    setAuditBusy("apply"); setAuditError("");
    const done = new Map<string, OrderAuditItem>();
    let failed = 0;
    let reason = "";
    for (const id of ids) {
      const audit = audits?.get(id);
      const order = latestOrders.current.find(o => o.id === id);
      // Sold, hidden or repriced since the scan: the suggestion no longer fits.
      if (!audit || !order || !isCurrentAudit(audit, order)) continue;
      const target = targetPriceForMode(audit, mode);
      if (target == null) continue;
      try {
        await invokeWfm("wfm_update_order", {
          orderId: id, platinum: target * bundleSize(order), quantity: order.quantity, visible: order.visible,
        } satisfies WfmUpdateOrderArgs);
        done.set(id, afterReprice(audit, target));
      } catch (e) {
        failed++;
        reason = e instanceof Error ? e.message : String(e);
      }
    }
    setAudits(prev => new Map([...(prev ?? []), ...done]));
    if (failed > 0) setAuditError(`Could not update ${plural(failed, "listing")}:${reason}`);
    await loadOrders();
    setAuditBusy(null);
  };

  const auditOf = (o: WfmManagedOrder) => {
    const audit = audits?.get(o.id);
    return audit && isCurrentAudit(audit, o) ? audit : null;
  };
  const summary = summarizeAudit(rows.flatMap(row => auditOf(row.order) ?? []));
  const unaudited = rows.filter(row => row.order.visible && !auditOf(row.order)).length;
  // Rows the search hides are left out: nobody approves a price they cannot see.
  const selectedIds = [...visibleOrders, ...rivenOrders].flatMap(({ order }) => {
    const audit = auditOf(order);
    return audit && !skipped.has(order.id) && targetPriceForMode(audit, mode) != null ? order.id : [];
  });

  const renderAudit = (o: WfmManagedOrder) => {
    const audit = auditOf(o);
    return audit && (
      <AuditLine order={o} audit={audit} mode={mode} selected={!skipped.has(o.id)} busy={auditBusy !== null || loading}
        onSelect={selected => setSkipped(prev => {
          const next = new Set(prev);
          if (selected) next.delete(o.id); else next.add(o.id);
          return next;
        })}
        onApply={() => reprice([o.id])} />
    );
  };

  return (
    <div className={WFM_PANEL}>
      <div className={`${WFM_SECTION_LABEL} ${WFM_SECTION_ROW} flex-wrap gap-y-1`}>
        <span>Active Listings ({nonRivenOrders.length})</span>
        <button className={WFM_REFRESH} onClick={loadOrders} title="Refresh">↻</button>
        {nonRivenOrders.length > 0 && <>
          <button className={WFM_BULK_SHOW} disabled={loading} onClick={() => setOrdersVisible([...orders.sell, ...orders.buy], true)} title="Make all listings visible">Show All</button>
          <button className={WFM_BULK_HIDE} disabled={loading} onClick={() => setOrdersVisible([...orders.sell, ...orders.buy], false)} title="Hide all listings">Hide All</button>
        </>}
        {rows.length > 0 && <>
          <button className={WFM_SCAN} onClick={scan} disabled={auditBusy !== null}
            title="Compares your visible listings with in-game competitors. Never changes a price by itself.">
            {auditBusy === "scan" ? "Scanning…" : "🩺 Scan My Listings"}
          </button>
          <select className={WFM_MODE} value={mode} disabled={auditBusy !== null} aria-label="Price suggestion mode"
            onChange={e => setMode(e.target.value as RepriceMode)}>
            <option value="beatBy1">Beat competitor by 1p</option>
            <option value="matchBest">Match competitor</option>
          </select>
        </>}
      </div>
      {[loadError, actionError, auditError].map((text, i) => text && <div key={i} className={WFM_ERROR} role="alert">{text}</div>)}
      {audits && (
        <div className={WFM_AUDIT_STRIP}>
          <span>
            🔴 {summary.undercut} undercut/outbid · 🟡 {summary.underpriced} underpriced/overpaying · 🟢 {summary.best} best price
            {summary.noCompetition > 0 && ` · ⚪ ${summary.noCompetition} without competition`}
          </span>
          {unaudited > 0 && (
            <span className="text-muted" title="One scan compares at most 30 different items; scan again for listings that changed since.">
              {plural(unaudited, "listing")} not compared
            </span>
          )}
          <button className={`${WFM_APPLY} ml-auto`} onClick={() => reprice(selectedIds)}
            disabled={auditBusy !== null || loading || selectedIds.length === 0}>
            {auditBusy === "apply" ? "Applying…" : `⚡ Apply Selected Suggestions (${selectedIds.length})`}
          </button>
        </div>
      )}
      <input
        className={WFM_SEARCH}
        type="text"
        placeholder="Search listings…"
        value={search}
        onChange={e => setSearch(e.target.value)}
      />
      {loading && rows.length === 0 ? <div className={WFM_EMPTY}>Loading…</div> :
       visibleOrders.length === 0 ? (q || !loadError) && <div className={WFM_EMPTY}>{q ? "No matching listings." : "No active listings."}</div> :
       // Rows stay during a reload, so that the page does not jump, but they cannot be used.
       <div className={WFM_ORDERS} inert={loading}>
         {visibleOrders.map(({ order: o, name }) => (
           <div key={o.id} className={`${WFM_ORDER_ROW} flex-wrap${o.visible ? "" : " opacity-50"}`}>
             <button
               className={WFM_VIS_BTN}
               title={o.visible ? "Visible — click to hide" : "Hidden — click to show"}
               onClick={() => toggleOrderVisible(o)}>
               {o.visible ? "👁" : "🚫"}
             </button>
             <span className={WFM_TYPES[o.type]}>{o.type === "sell" ? "Sell" : "Buy"}</span>
             <span className={WFM_ORDER_NAME}>{name}</span>
             <span className={WFM_ORDER_PRICE}>{fmt(o.platinum)}p</span>
             <span className={WFM_ORDER_QTY}>×{o.quantity}</span>
             <button className={WFM_SM_OFF} onClick={() => startEdit({ order: o, name })}>Edit</button>
             <button className={WFM_SM_DEL} onClick={() => deleteOrder(o.id)} title="Delete" aria-label="Delete">✕</button>
             {renderAudit(o)}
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
            onSave: saveEdit, saving, error: saveError,
          }}
        />
      )}
      <RivensSection
        visible={visible}
        rivenOrders={rivenOrders}
        renderAudit={renderAudit}
        onEditOrder={startEdit}
        onDeleteOrder={deleteOrder}
        onToggleOrderVisible={toggleOrderVisible}
        onBulkOrdersVisible={vis => setOrdersVisible(rivenOrders.map(row => row.order), vis)}
      />
    </div>
  );
});

// ── Messages panel ────────────────────────────────────────────────────────────

function loadQuickPhrases(): QuickPhrase[] {
  let raw: string | null = null;
  try { raw = localStorage.getItem(QUICK_PHRASES_STORAGE_KEY); } catch { /* no storage: the defaults */ }
  return parseQuickPhrases(raw);
}

/** Ready-made chat lines, copied with one click for the player to paste. */
function QuickPhraseBar({ player, picked, onUnpick }: {
  player: string | null;
  /** The user chose `player`, rather than it being the last to whisper. */
  picked: boolean;
  onUnpick: () => void;
}) {
  const [phrases, setPhrases]   = useState(loadQuickPhrases);
  const [copied, showCopied]    = useFlash<string>(1500);
  const [failed, showFailed]    = useFlash<string>(1500);
  const [adding, setAdding]     = useState(false);
  const [label, setLabel]       = useState("");
  const [template, setTemplate] = useState("");

  /** Store the list, and show it as it will be read back: cleaned, with ids. */
  const save = (next: QuickPhrase[]) => {
    const raw = JSON.stringify(next);
    // Without storage the change lasts until the app is closed.
    try { localStorage.setItem(QUICK_PHRASES_STORAGE_KEY, raw); } catch { /* see above */ }
    setPhrases(parseQuickPhrases(raw));
  };

  const copy = (id: string, text: string) => {
    navigator.clipboard.writeText(text).then(() => showCopied(id), () => showFailed(id));
  };

  const canAdd = label.trim() !== "" && template.trim() !== "";
  const add = () => {
    if (!canAdd) return;
    save([...phrases, { id: "", label, template }]);
    setLabel(""); setTemplate(""); setAdding(false);
  };

  return (
    <div className={WFM_QUICK}>
      <div className={WFM_QUICK_ROW}>
        <span className="orokin-eyebrow">Quick message</span>
        <span className="text-11 text-muted">
          {player ? <>→ <strong className="text-foreground">{player}</strong></> : "No player, copies a plain message"}
        </span>
        {picked && (
          <button className={WFM_LOGOUT} onClick={onUnpick} title="Clear the selection and go back to the last player who whispered" aria-label="Clear the player selection">×</button>
        )}
      </div>
      <div className={WFM_QUICK_ROW}>
        {phrases.map(p => {
          const text = formatQuickPhrase(p.template, player);
          return (
            <span key={p.id} className="flex items-center">
              <button className={`${WFM_SM_INVITE} disabled:opacity-50`} disabled={!text} title={text} onClick={() => copy(p.id, text)}>
                {copied === p.id ? "✓ Copied" : failed === p.id ? "Could not copy" : p.label}
              </button>
              <button className={WFM_LOGOUT} onClick={() => save(phrases.filter(other => other.id !== p.id))}
                title="Delete template" aria-label={`Delete the ${p.label} template`}>×</button>
            </span>
          );
        })}
        <button className={`${WFM_SM_OFF} disabled:opacity-50`} onClick={() => setAdding(open => !open)}
          disabled={!adding && phrases.length >= MAX_QUICK_PHRASES}
          title={phrases.length >= MAX_QUICK_PHRASES ? `You can add up to ${MAX_QUICK_PHRASES} templates` : undefined}>
          {adding ? "Cancel" : "+ Add"}
        </button>
      </div>
      {adding && (
        <form className="flex items-center gap-1.25" onSubmit={e => { e.preventDefault(); add(); }}>
          <input className={`${WFM_INPUT} max-w-28`} autoFocus maxLength={24} placeholder="Name" aria-label="Template name"
            value={label} onChange={e => setLabel(e.target.value)} />
          <input className={WFM_INPUT} maxLength={200} placeholder="/w {player} Hi! …" aria-label="Template text"
            title="{player} is replaced with the player's name" value={template} onChange={e => setTemplate(e.target.value)} />
          <button type="submit" className={WFM_APPLY} disabled={!canAdd}>Save</button>
        </form>
      )}
    </div>
  );
}

/** A message with an id of its own: the list loses entries at both ends. */
type ListedWhisper = WfmWhisper & { id: number };

const MessagesPanel = memo(function MessagesPanel({ visible }: { visible: boolean }) {
  const [whispers, setWhispers] = useState<ListedWhisper[]>([]);
  /** The message whose text was just copied, or could not be. */
  const [copied, showCopied]    = useFlash<string>(2000);
  const [failed, showFailed]    = useFlash<string>(2000);
  const [pickedPlayer, setPickedPlayer] = useState<string | null>(null);
  const bottomRef               = useRef<HTMLDivElement>(null);
  const lastId                  = useRef(0);
  const scrolledTo              = useRef(0);

  useEffect(() => {
    const unlisten = listen<WfmWhisper>(TAURI_EVENTS.WFM_WHISPER, e => {
      const id = ++lastId.current;
      setWhispers(prev => appendWhisper(prev, { ...e.payload, id }));
    });
    return () => { unlisten.then(fn => fn()); };
  }, []);

  // Only a message not shown before moves the list; dismissing one must not. What
  // arrived out of sight is scrolled to on return: a hidden list cannot scroll.
  const newest = whispers[whispers.length - 1]?.id ?? 0;
  useEffect(() => {
    if (!visible || newest <= scrolledTo.current) return;
    scrolledTo.current = newest;
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [newest, visible]);

  const copyInvite = ({ id, from }: ListedWhisper) => {
    const msg = `/w ${from} Hi! I'm online, come to my orbiter.`;
    navigator.clipboard.writeText(msg).then(() => showCopied(String(id)), () => showFailed(String(id)));
  };

  /** The messages of a finished trade go once the thanks are on the clipboard. */
  const copyAndClear = ({ id, from }: ListedWhisper, msg: string) => {
    navigator.clipboard.writeText(msg).then(
      () => setWhispers(prev => prev.filter(w => w.from !== from)),
      () => showFailed(String(id)),
    );
  };

  // Local player sold `item` to `from` (local player sent a "want to sell" whisper).
  const copySold = (w: ListedWhisper) =>
    copyAndClear(w, w.item ? `/w ${w.from} ${w.item} sold! Thank you.` : `/w ${w.from} Sold! Thank you.`);

  // Local player bought `item` from `from` (local player sent a "want to buy" whisper).
  const copyBought = (w: ListedWhisper) =>
    copyAndClear(w, w.item ? `/w ${w.from} Got it, thanks!` : `/w ${w.from} Thank you!`);

  // A choice holds while that player's messages are on screen.
  const picked = pickedPlayer !== null && whispers.some(w => w.from === pickedPlayer);
  const activePlayer = picked ? pickedPlayer : whispers.filter(w => w.incoming).pop()?.from ?? null;

  return (
    <>
    <QuickPhraseBar player={activePlayer} picked={picked} onUnpick={() => setPickedPlayer(null)} />
    <div className={WFM_PANEL}>
      {whispers.length === 0 ? (
        <div className={WFM_EMPTY}>
          <div>No trade messages yet.</div>
          <div className="mt-1 text-11 text-muted">
            When someone whispers you a warframe.market trade offer, it appears here.
          </div>
        </div>
      ) : (
        <>
          <button className={WFM_CLEAR} onClick={() => setWhispers([])}>Clear all</button>
          {whispers.map(w => (
            <div key={w.id} className={WFM_WHISPER}>
              <div className={WFM_W_HEADER}>
                <button className={`${WFM_W_FROM} cursor-pointer border-0 bg-transparent p-0 hover:text-orokin-bright`}
                  onClick={() => setPickedPlayer(w.from)} title="Address quick messages to this player">{w.from}</button>
                <span className="flex items-center gap-1.5">
                  <span className={WFM_W_DIR}>{w.incoming ? "↙ incoming" : "↗ outgoing"}</span>
                  <span className={WFM_W_TIME}>{w.timestamp}</span>
                </span>
              </div>
              {w.item && (
                <div className={WFM_W_SUMMARY}>
                  {w.direction === "sell" ? "Sell" : "Buy"}: <span className={WFM_W_ITEM}>{w.item}</span>
                  {w.price && <span className={WFM_W_PRICE}> · {fmt(w.price)}p</span>}
                </div>
              )}
                <div className={WFM_W_ACTIONS}>
                  <button className={WFM_SM_INVITE} onClick={() => copyInvite(w)}>
                    {copied === String(w.id) ? "✓ Copied!" : failed === String(w.id) ? "Could not copy" : "📋 Copy invite"}
                  </button>
                  {w.direction === "sell" ? (
                    <button className={WFM_SM_SAVE} onClick={() => copySold(w)}>
                      ✓ Sold
                    </button>
                  ) : (
                    <button className={WFM_SM_SAVE} onClick={() => copyBought(w)}>
                      ✓ Bought
                    </button>
                  )}
                  <button className={WFM_SM_OFF} onClick={() => setWhispers(prev => prev.filter(other => other.id !== w.id))}>
                    Dismiss
                  </button>
                </div>
            </div>
          ))}
          <div ref={bottomRef} />
        </>
      )}
    </div>
    </>
  );
});

// ── Main export ───────────────────────────────────────────────────────────────

function WfmTrading({ wfmItems, onUnreadChange, onLoginChange, refreshKey, autoStatus, windowHidden, visible }: Props) {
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

  /** Goes up when the user picks a status or logs out: an older answer is worth nothing then. */
  const statusEpoch = useRef(0);

  const syncStatus = () => {
    const epoch = statusEpoch.current;
    invoke<string>("wfm_fetch_status")
      .then(async (s) => {
        if (epoch !== statusEpoch.current) return;
        if (s !== "online" && s !== "ingame" && s !== "invisible" && s !== "offline") return;
        if (s === "offline" && !autoStatusRef.current && targetStatusRef.current && !reconnectingRef.current) {
          // WFM dropped our status — silently reapply the last known target
          reconnectingRef.current = true;
          const target = targetStatusRef.current;
          const restored = await invoke(TAURI_COMMANDS.WFM_SET_STATUS, { status: target }).then(() => true, () => false);
          if (epoch === statusEpoch.current) setWfmStatus(restored ? target : "offline");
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
  // Not while hidden: then it checks once as soon as the window is back. On another page
  // it only runs if the status is ours to restore; otherwise it would just redraw a dot.
  useActiveInterval(syncStatus, 2 * 60 * 1000, visible || (!windowHidden && !autoStatus), username !== null);

  // Registered once and asked at every message: re-registering for each tab or page
  // could miss the one that arrives in between.
  const countsAsUnread = isUnread({ loggedIn: username !== null, visible, tab });
  const countsAsUnreadRef = useRef(countsAsUnread);
  countsAsUnreadRef.current = countsAsUnread;
  useEffect(() => {
    const unlisten = listen(TAURI_EVENTS.WFM_WHISPER, () => {
      if (countsAsUnreadRef.current) setUnread(n => n + 1);
    });
    return () => { unlisten.then(fn => fn()); };
  }, []);
  // The list came on screen, or went with the logout.
  useEffect(() => { if (!countsAsUnread) setUnread(0); }, [countsAsUnread]);
  const hasUnread = unread > 0;
  useEffect(() => onUnreadChange(hasUnread), [hasUnread, onUnreadChange]);

  const logout = () => {
    invoke("wfm_logout").catch(() => {});
    statusEpoch.current++;
    // The next account starts without the status this one wanted.
    targetStatusRef.current = null;
    setWfmStatus("offline");
    setStatusOpen(false);
    setStatusError("");
    setUsername(null);
    onLoginChange(null);
  };

  if (checking) {
    return <div className={WFM_LOGIN_WRAP}><div className="mt-10">Connecting to warframe.market…</div></div>;
  }

  if (!username) {
    // The status is asked for at once: the first poll is two minutes away.
    return <LoginPanel onLogin={u => { setUsername(u); onLoginChange(u); syncStatus(); }} />;
  }

  return (
    <div className={WFM_TRADING}>
      <div className={WFM_HEADER}>
        <div className={WFM_TABS}>
          <button className={tab === "listings" ? WFM_TAB_ON : WFM_TAB} onClick={() => setTab("listings")}>Listings</button>
          <button className={tab === "messages" ? WFM_TAB_ON : WFM_TAB} onClick={() => setTab("messages")}>
            Messages {unread > 0 && <span className={WFM_BADGE}>{unread}</span>}
          </button>
        </div>
        <div className={WFM_SESSION}>
          <div className={WFM_STATUS_WRAP} ref={statusMenuRef}>
            <button
              className={WFM_STATUS_BTN}
              disabled={statusBusy}
              aria-expanded={statusOpen}
              title={wfmStatus === "offline"
                ? "WFM set you offline. Reconnecting automatically; click to choose a status yourself."
                : `Status: ${WFM_STATUS_META[wfmStatus].label}. Click to change.`}
              onClick={() => setStatusOpen(o => !o)}
            >
              <span className={`${WFM_STATUS_DOT} ${wfmStatus === "offline" ? "bg-muted/40" : WFM_STATUS_META[wfmStatus].dot}`} />
              {wfmStatus === "offline" ? "Offline" : WFM_STATUS_META[wfmStatus].label}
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
                      statusEpoch.current++;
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
          <button className={WFM_LOGOUT} onClick={logout} title="Sign out">⏻</button>
        </div>
      </div>

      {statusError && (
        <div className="border-b border-danger/20 bg-danger/8 px-3 py-1 text-11 text-red">
          {statusError}
        </div>
      )}

      <div className={tab === "listings" ? "contents" : "hidden"}>
        <ListingsPanel wfmItems={wfmItems} refreshKey={refreshKey} visible={visible && tab === "listings"} />
      </div>
      {/* Stays mounted so whispers are collected while the other tab is open. */}
      <div className={tab === "messages" ? "contents" : "hidden"}>
        <MessagesPanel visible={visible && tab === "messages"} />
      </div>
    </div>
  );
}

// Every prop is stable between seller snapshots, which re-render `App`.
export default memo(WfmTrading);
