import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "./constants/tauri";
import WfmTrading from "./market/WfmTrading";
import SellerView from "./seller/SellerView";
import type { SellerState } from "./seller/types";
import type { WfmItem } from "./types/market";

type Page = "seller" | "trading";

const POLL_MS = 2000;

export default function App() {
  const [page, setPage] = useState<Page>("seller");
  const [state, setState] = useState<SellerState | null>(null);
  const [items, setItems] = useState<WfmItem[]>([]);
  const [username, setUsername] = useState<string | null>(null);
  const [unread, setUnread] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);

  // What is on screen. The backend answers null while that is still current,
  // so an idle poll renders nothing.
  const seen = useRef<Pick<SellerState, "version" | "username">>({ version: 0, username: null });
  const refresh = useCallback(() => {
    const { version, username } = seen.current;
    invoke<SellerState | null>("seller_state_if_changed", { since: version, knownUsername: username })
      .then(next => {
        if (!next) return;
        seen.current = { version: next.version, username: next.username };
        setState(next);
      })
      .catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, POLL_MS);
    return () => clearInterval(timer);
  }, [refresh]);

  useEffect(() => {
    invoke<WfmItem[]>("fetch_wfm_items").then(setItems).catch(() => {});
    const unlisten = listen(TAURI_EVENTS.LISTINGS_CHANGED, () => setRefreshKey(k => k + 1));
    return () => { unlisten.then(off => off()); };
  }, []);

  const imageMap = useMemo(
    () => new Map(items.flatMap(i => (i.thumb ? [[i.item_name.toLowerCase(), i.thumb] as const] : []))),
    [items],
  );

  const onLoginChange = useCallback((name: string | null) => {
    setUsername(name);
    if (name) invoke("seller_resume").catch(() => {});
    else invoke("seller_set_mode", { mode: "stopped" }).catch(() => {});
  }, []);
  const onNewWhisper = useCallback(() => setUnread(true), []);

  const open = (next: Page) => {
    setPage(next);
    if (next === "trading") setUnread(false);
  };

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-(--header-h) shrink-0 items-center gap-1 border-b border-border bg-surface px-3">
        <h1 className="mr-4 text-14 font-bold">FrameForge Trader</h1>
        {([["seller", "Otomatik satıcı"], ["trading", "İlanlar ve mesajlar"]] as const).map(([id, label]) => (
          <button key={id} onClick={() => open(id)} aria-current={page === id ? "page" : undefined}
            className={`cursor-pointer rounded-6 px-3 py-1.5 text-13 font-semibold ${page === id ? "bg-white/10 text-foreground" : "text-muted hover:text-foreground"}`}>
            {label}
            {id === "trading" && unread && page !== "trading" && <span className="ml-1.5 inline-block size-2 rounded-full bg-accent" aria-label="yeni mesaj" />}
          </button>
        ))}
        <span className="ml-auto text-12 text-muted">
          {username ?? <button className="cursor-pointer text-info hover:underline" onClick={() => open("trading")}>Giriş yapılmadı</button>}
        </span>
      </header>
      <main className="min-h-0 flex-1">
        <div className={page === "seller" ? "h-full" : "hidden"}>
          {state && <SellerView state={state} onChanged={refresh} />}
        </div>
        {/* Stays mounted: it restores the session and collects whispers. */}
        <div className={page === "trading" ? "h-full overflow-y-auto" : "hidden"}>
          <WfmTrading wfmItems={items} imageMap={imageMap} onNewWhisper={onNewWhisper} onLoginChange={onLoginChange}
            refreshKey={refreshKey} autoStatus={state?.mode === "live" && state.config.autoStatus} />
        </div>
      </main>
    </div>
  );
}
