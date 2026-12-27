import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "./constants/tauri";
import ItemMarketPopup from "./market/LazyItemMarketPopup";
import ErrorBoundary from "./shared/ErrorBoundary";
import { findItemByName } from "./lib/itemLookup";
import { keepSame } from "./shared/keepSame";
import { createPollSchedule } from "./shared/pollSchedule";
import { useIdleEvictor } from "./shared/useIdleEvictor";
import { useWindowActive } from "./shared/useWindowActive";
import { useWindowHidden } from "./shared/useWindowHidden";
import type { InspectedItem } from "./seller/lines";
import { opportunityCount } from "./seller/insights";
import { isQuietHour } from "./seller/presets";
import SellerView from "./seller/SellerView";
import ToastStack from "./seller/ToastStack";
import type { Mode, SellerState } from "./seller/types";
import type { WfmItem } from "./types/market";

// The seller page is what opens first, so only that one is part of the start-up code.
const AnalyticsView = lazy(() => import("./seller/AnalyticsView"));
const MarketIntelView = lazy(() => import("./intel/MarketIntelView"));
const OpportunitiesView = lazy(() => import("./seller/OpportunitiesView"));
const WfmTrading = lazy(() => import("./market/WfmTrading"));

const LOADING = <div className="p-4 text-12 text-muted" role="status">Loading…</div>;

/** This module runs at launch, so the session starts with the app. */
const SESSION_START = Date.now();

type Page = "seller" | "opportunities" | "analytics" | "intel" | "trading";

/** The third entry is the label of a narrow window, so that five tabs fit. */
const PAGES: [Page, string, string?][] = [
  ["seller", "Auto Seller", "Seller"],
  ["opportunities", "Opportunities"],
  ["analytics", "Analytics"],
  ["intel", "Market Guide", "Guide"],
  ["trading", "Orders & Chat", "Orders"],
];

const STATUS: Record<Mode, { label: string; color: string }> = {
  live: { label: "Live", color: "text-success" },
  trial: { label: "Trial", color: "text-orokin" },
  stopped: { label: "Stopped", color: "text-muted" },
};

/** One ring of the emblem's rose: the same petal, turned around the middle. */
function Petals({ d, turns, color, opacity }: { d: string; turns: number[]; color: string; opacity: number }) {
  return (
    <g fill={color} fillOpacity={opacity} stroke={color} strokeWidth="0.7" strokeLinejoin="round">
      {turns.map(turn => <path key={turn} d={d} transform={`rotate(${turn} 16 16)`} />)}
    </g>
  );
}

/** A blue lotus-rose in a gold Orokin frame. */
function Emblem() {
  return (
    <svg viewBox="0 0 32 32" className="size-8 shrink-0 drop-shadow-[0_0_5px_rgba(56,189,248,0.55)]" fill="none" aria-hidden="true">
      <g stroke="#e0b454" strokeLinecap="round" strokeLinejoin="round">
        <path d="M16 1 31 16 16 31 1 16Z" strokeWidth="1.1" />
        <path d="M5.5 8.5A13 13 0 0 1 8.5 5.5M23.5 5.5A13 13 0 0 1 26.5 8.5M26.5 23.5A13 13 0 0 1 23.5 26.5M8.5 26.5A13 13 0 0 1 5.5 23.5"
          strokeWidth="0.9" />
      </g>
      <Petals d="M16 16C12 13 12 8.5 16 4.5 20 8.5 20 13 16 16Z" turns={[0, 90, 180, 270]} color="#60a5fa" opacity={0.3} />
      <Petals d="M16 16C12.4 13.4 12.6 9.6 16 6.6 19.4 9.6 19.6 13.4 16 16Z" turns={[45, 135, 225, 315]} color="#38bdf8" opacity={0.35} />
      <Petals d="M16 16C13.6 14.4 13.8 12 16 10 18.2 12 18.4 14.4 16 16Z" turns={[0, 72, 144, 216, 288]} color="#38d9c0" opacity={0.45} />
      <circle cx="16" cy="16" r="1.5" fill="#e0f7ff" />
    </svg>
  );
}

export default function App() {
  const [page, setPage] = useState<Page>("seller");
  const [state, setState] = useState<SellerState | null>(null);
  const [items, setItems] = useState<WfmItem[]>([]);
  const [username, setUsername] = useState<string | null>(null);
  const [unread, setUnread] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const [inspected, setInspected] = useState<InspectedItem | null>(null);

  // What is on screen. The backend answers null while that is still current,
  // so an idle poll renders nothing.
  const seen = useRef<{ version: number; planVersion: number | null; username: string | null }>(
    { version: 0, planVersion: null, username: null },
  );
  const refresh = useCallback(() => {
    const { version, planVersion, username } = seen.current;
    invoke<SellerState | null>("seller_state_if_changed", { since: version, sincePlan: planVersion, knownUsername: username })
      .then(next => {
        if (!next) return;
        seen.current = { version: next.version, planVersion: next.planVersion, username: next.username };
        setState(prev => ({
          ...next,
          plan: next.planUnchanged ? prev?.plan ?? null : next.plan,
          managed: keepSame(prev?.managed, next.managed),
          managedBuys: keepSame(prev?.managedBuys, next.managedBuys),
          salesSummary: keepSame(prev?.salesSummary, next.salesSummary),
        }));
      })
      .catch(() => {});
  }, []);
  useEffect(() => createPollSchedule({
    refresh,
    isHidden: () => document.hidden,
    // Wrapped: the browser's timers must not be called as methods of this object.
    setInterval: (run, ms) => window.setInterval(run, ms),
    clearInterval: timer => window.clearInterval(timer),
    onVisibilityChange: changed => {
      document.addEventListener("visibilitychange", changed);
      return () => document.removeEventListener("visibilitychange", changed);
    },
  }), [refresh]);

  // Thousands of items, only needed by the trading tab, the market popup and the
  // price watch search, so they are fetched when one is first opened. A failed
  // fetch is retried the next time one is.
  const [searchingItems, setSearchingItems] = useState(false);
  const wantsItems = page === "trading" || inspected !== null || searchingItems;
  const itemsRequested = useRef(false);
  useEffect(() => {
    if (!wantsItems || itemsRequested.current) return;
    itemsRequested.current = true;
    invoke<WfmItem[]>("fetch_wfm_items")
      // Dropped if the list was let go of in the meantime.
      .then(list => { if (itemsRequested.current) setItems(list); })
      .catch(() => { itemsRequested.current = false; });
  }, [wantsItems]);
  // Let go of only while hidden; the backend reads them back from its disk cache.
  const windowHidden = useWindowHidden();
  useIdleEvictor(wantsItems || !windowHidden, windowHidden, () => {
    itemsRequested.current = false;
    setItems(prev => (prev.length ? [] : prev));
  });

  useEffect(() => {
    const unlisten = listen(TAURI_EVENTS.LISTINGS_CHANGED, () => setRefreshKey(k => k + 1));
    return () => { unlisten.then(off => off()); };
  }, []);

  const inspectedImage = useMemo(
    () => (inspected ? findItemByName(items, inspected.name)?.thumb ?? undefined : undefined), [items, inspected]);

  const onLoginChange = useCallback((name: string | null) => {
    setUsername(name);
    if (name) invoke("seller_resume").catch(() => {});
    else invoke("seller_set_mode", { mode: "stopped" }).catch(() => {});
  }, []);

  const closeInspected = useCallback(() => setInspected(null), []);
  const reloadListings = useCallback(() => setRefreshKey(k => k + 1), []);

  // The market guide is mounted on its first visit and keeps its report until it
  // has been out of use for a while.
  const [intelOpened, setIntelOpened] = useState(false);
  useIdleEvictor(page === "intel" || !intelOpened, windowHidden, () => setIntelOpened(false));
  const trimUiMemory = useCallback(() => { if (page !== "intel") setIntelOpened(false); }, [page]);

  const open = (next: Page) => {
    setPage(next);
    if (next === "intel") setIntelOpened(true);
  };

  // Called at the moment of an alert. The snapshot may be from before the hour changed:
  // nothing is rendered just because quiet hours began.
  const soundAlerts = () => {
    const quiet = state?.config.quietHours;
    const muted = !!quiet?.muteSounds && (!!state?.inQuietHours || isQuietHour(new Date().getHours(), quiet));
    return (state?.config.soundAlerts ?? true) && !muted;
  };

  const plan = state?.plan ?? null;
  const chances = useMemo(() => opportunityCount(plan), [plan]);
  const status = state ? STATUS[state.mode] : null;
  // No pulsing while the player is in the game: an idle window repaints nothing.
  const pulse = useWindowActive() ? "live-dot" : "";

  return (
    <div className="flex h-full flex-col">
      <header className="relative flex h-(--header-h) shrink-0 items-center gap-3 border-b border-border bg-surface/80 px-3">
        <span className="pointer-events-none absolute inset-x-0 -bottom-px h-px bg-linear-to-r from-transparent via-orokin/60 to-transparent" />
        <div className="flex shrink-0 items-center gap-2">
          <Emblem />
          {/* Narrow windows keep the emblem only, so the tabs and status fit. */}
          <h1 className="text-14 font-bold tracking-0.02 max-[1000px]:sr-only">Rose<span className="text-orokin">WF</span></h1>
        </div>
        <nav className="flex h-full min-w-0 items-stretch" aria-label="Pages">
          {PAGES.map(([id, label, short]) => (
            <button key={id} onClick={() => open(id)} aria-current={page === id ? "page" : undefined}
              className={`flex cursor-pointer items-center gap-1.5 whitespace-nowrap border-b-2 px-2.5 text-13 font-semibold transition-colors max-[900px]:px-1.5 max-[900px]:text-12 ${page === id
                ? "border-orokin bg-linear-to-t from-orokin/12 to-transparent text-orokin-bright"
                : "border-transparent text-muted hover:text-foreground"}`}>
              {short ? <><span className="max-[900px]:hidden">{label}</span><span className="min-[900px]:hidden">{short}</span></> : label}
              {id === "opportunities" && chances > 0 && (
                <span className="orokin-badge text-void-teal" title="Items with a buyer or a rising price, and sets you can complete">{chances}</span>
              )}
              {id === "trading" && unread && page !== "trading" && (
                <span className={`size-2 rounded-full bg-void-teal text-void-teal ${pulse}`} role="img" aria-label="new message" />
              )}
            </button>
          ))}
        </nav>
        <div className="ml-auto flex shrink-0 items-center gap-2 rounded-full border border-border bg-background/70 px-3 py-1 text-11">
          <span className={`flex items-center gap-1.5 font-bold ${status?.color ?? "text-muted"}`}>
            <span className={`size-2 rounded-full bg-current ${state && state.mode !== "stopped" ? pulse : ""}`} />
            {status?.label ?? "Connecting…"}
          </span>
          {state && (
            <span className="border-l border-border pl-2 text-muted" title={state.gameRunning ? "Warframe open" : "Warframe closed"}>
              <span className="max-[900px]:hidden">Warframe</span><span className="min-[900px]:hidden">WF</span> {state.gameRunning ? "open" : "closed"}
            </span>
          )}
          <span className="max-w-32 truncate border-l border-border pl-2 max-[900px]:max-w-20">
            {username ?? <button className="cursor-pointer text-info hover:underline" onClick={() => open("trading")}>Sign in</button>}
          </span>
        </div>
      </header>
      <main className="min-h-0 flex-1">
        <div className={page === "seller" ? "h-full" : "hidden"}>
          <ErrorBoundary name="Auto Seller" resetKey={page}>
            {state && (
              <SellerView state={state} onChanged={refresh} onInspect={setInspected} onTrimUiMemory={trimUiMemory}
                visible={page === "seller" && !windowHidden} />
            )}
          </ErrorBoundary>
        </div>
        {/* Boundaries of its own for each: one page loading or crashing never hides another. */}
        {page === "opportunities" && state && (
          <ErrorBoundary name="Opportunities" resetKey={page}>
            <Suspense fallback={LOADING}>
              <OpportunitiesView plan={state.plan} managed={state.managed} mode={state.mode} busy={state.busy} error={state.error}
                onChanged={refresh} onInspect={setInspected} wfmItems={items} onItemSearch={setSearchingItems} />
            </Suspense>
          </ErrorBoundary>
        )}
        {page === "analytics" && state && (
          <ErrorBoundary name="Analytics" resetKey={page}>
            <Suspense fallback={LOADING}>
              <AnalyticsView plan={state.plan} salesSummary={state.salesSummary} sessionStart={SESSION_START} />
            </Suspense>
          </ErrorBoundary>
        )}
        {intelOpened && (
          <div className={page === "intel" ? "h-full" : "hidden"}>
            <ErrorBoundary name="Market Guide" resetKey={page}>
              <Suspense fallback={LOADING}>
                <MarketIntelView onInspect={setInspected} visible={page === "intel" && !windowHidden} />
              </Suspense>
            </ErrorBoundary>
          </div>
        )}
        {/* Mounted at launch and for good: it restores the session and collects
            whispers. Being lazy only lets the seller page paint before it. */}
        <div className={page === "trading" ? "h-full overflow-y-auto" : "hidden"}>
          <ErrorBoundary name="Orders & Chat" resetKey={page}>
            <Suspense fallback={LOADING}>
              <WfmTrading wfmItems={items} onUnreadChange={setUnread} onLoginChange={onLoginChange}
                refreshKey={refreshKey} autoStatus={state?.mode === "live" && state.config.autoStatus} windowHidden={windowHidden}
                visible={page === "trading" && !windowHidden} />
            </Suspense>
          </ErrorBoundary>
        </div>
      </main>
      <footer className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-border/70 bg-surface/60 px-3 py-1 text-10 text-muted">
        <span>RoseWF v1.0.0 — Final release. No further updates are planned.</span>
        <span>Fork of FrameForge · Licensed under GNU General Public License v3.0 (GPL-3.0)</span>
      </footer>
      <ToastStack
        soundAlerts={soundAlerts}
        onInspect={setInspected}
      />
      {inspected && (
        <ErrorBoundary key={`${inspected.slug}:${inspected.rank ?? ""}:${inspected.subtype ?? ""}`}
          name="Item market" onClose={closeInspected}>
          <ItemMarketPopup
            urlName={inspected.slug}
            displayName={inspected.name}
            imageName={inspectedImage}
            isLoggedIn={!!username}
            myUsername={username ?? undefined}
            prefillModRank={inspected.rank ?? undefined}
            prefillSubtype={inspected.subtype ?? undefined}
            onClose={closeInspected}
            onOrderPosted={reloadListings}
          />
        </ErrorBoundary>
      )}
    </div>
  );
}
