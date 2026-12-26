// The price watches: what is being looked for, and what the market last offered.
import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "../constants/tauri";
import type { WfmItem } from "../types/market";
import { Empty, Panel } from "./cards";
import { ItemName, type InspectedItem } from "./lines";
import { BTN, CopyButton } from "./tableTools";
import { agoLabel, MAX_WATCH_ITEMS, parsePrice, SIDE_LABEL, watchGap, type WatchItem } from "./watchlistLogic";

const INPUT = "rounded-4 border border-border/80 bg-black/25 px-2 py-1 text-12 text-foreground outline-none focus:border-orokin";
const MAX_MATCHES = 8;

/** Picking an item opens its market popup, where rank and subtype are chosen. */
function ItemSearch({ items, onPick }: { items: WfmItem[]; onPick: (item: InspectedItem) => void }) {
  const [query, setQuery] = useState("");
  const matches = useMemo(() => {
    const wanted = query.trim().toLowerCase();
    if (wanted.length < 2) return [];
    return items.filter(i => i.item_name.toLowerCase().includes(wanted)).slice(0, MAX_MATCHES);
  }, [items, query]);
  return (
    <div className="mb-2">
      <input autoFocus type="search" value={query} onChange={e => setQuery(e.target.value)} className={`${INPUT} w-full`}
        placeholder={items.length ? "Eşya ara (en az 2 harf)…" : "Eşya listesi yükleniyor…"} aria-label="Alarm kurulacak eşyayı ara" />
      {matches.length > 0 && (
        <ul className="mt-1 flex flex-wrap gap-1">
          {matches.map(i => (
            <li key={i.url_name}>
              <button type="button" className={BTN} onClick={() => onPick({ slug: i.url_name, name: i.item_name })}>{i.item_name}</button>
            </li>
          ))}
        </ul>
      )}
      <p className="mt-1 text-11 text-muted">Eşyayı seçip açılan pencerede "🔔 Alarm Kur" düğmesine bas.</p>
    </div>
  );
}

function WatchRow({ item, onInspect, onUpdate, onRemove }: {
  item: WatchItem;
  onInspect?: (item: InspectedItem) => void;
  onUpdate: (id: number, patch: { targetPrice?: number; enabled?: boolean }) => void;
  onRemove: (id: number) => void;
}) {
  const { met, label } = watchGap(item);
  const variant = [item.rank != null ? `rank ${item.rank}` : null, item.subtype].filter(Boolean).join(", ");
  const commit = (field: HTMLInputElement) => {
    const price = parsePrice(field.value);
    if (price == null) field.value = String(item.targetPrice);
    else if (price !== item.targetPrice) onUpdate(item.id, { targetPrice: price });
  };
  return (
    <li className={`flex flex-wrap items-center gap-x-3 gap-y-1 rounded-6 px-2 py-1.5 hover:bg-white/5 ${item.enabled ? "" : "opacity-60"}`}>
      <div className="min-w-44 flex-1">
        <div className="truncate font-semibold">
          <ItemName item={item} onInspect={onInspect} className="max-w-full truncate align-bottom" />
        </div>
        <div className="text-11 text-muted">
          {[variant, item.ingameOnly ? "sadece oyunda" : "oyunda + çevrimiçi", agoLabel(item.lastCheckedAt)].filter(Boolean).join(" · ")}
        </div>
      </div>
      <label className="flex items-center gap-1 text-12 text-muted">
        {SIDE_LABEL[item.side]}
        {/* Keyed by the saved value, so a change from elsewhere shows up. */}
        <input key={item.targetPrice} type="number" min={1} step={1} defaultValue={item.targetPrice} className={`${INPUT} w-20`}
          aria-label={`${item.name} hedef fiyatı`} onBlur={e => commit(e.currentTarget)}
          onKeyDown={e => e.key === "Enter" && commit(e.currentTarget)} />
        p
      </label>
      <span className="min-w-36 text-12 tabular-nums">
        {item.lastBestPrice == null ? <span className="text-muted">–</span> : (
          <><strong className="text-price-platinum">{item.lastBestPrice}p</strong> <span className="text-muted">{item.lastBestUser}</span></>
        )}
      </span>
      <span className={`orokin-badge tabular-nums ${!item.enabled ? "text-muted" : met ? "text-success" : "text-warning"}`}>{label}</span>
      {item.enabled && item.lastWhisper && <CopyButton label="Fısıltı kopyala" text={item.lastWhisper} />}
      <label className="flex items-center gap-1 text-11 text-muted">
        <input type="checkbox" checked={item.enabled} onChange={e => onUpdate(item.id, { enabled: e.target.checked })} />
        Etkin
      </label>
      <button type="button" className={BTN} onClick={() => onRemove(item.id)} aria-label={`${item.name} alarmını sil`}>Sil</button>
    </li>
  );
}

export default function WatchlistPanel({ wfmItems, onSearchOpenChange, onInspect }: {
  wfmItems: WfmItem[];
  /** The item list is large, so it is only loaded while the search is open. */
  onSearchOpenChange: (open: boolean) => void;
  onInspect?: (item: InspectedItem) => void;
}) {
  const [watches, setWatches] = useState<WatchItem[]>([]);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState("");

  const reload = useCallback(() => {
    invoke<WatchItem[]>("watchlist_list").then(setWatches).catch(e => setError(String(e)));
  }, []);
  useEffect(() => {
    // Listening first: nothing that happens during the first load is missed.
    const listeners = [TAURI_EVENTS.WATCHLIST_ALERT, TAURI_EVENTS.WATCHLIST_UPDATED].map(event => listen(event, reload));
    reload();
    return () => { listeners.forEach(l => l.then(off => off())); };
  }, [reload]);

  const run = (command: string, args?: Record<string, unknown>) => {
    setError("");
    invoke(command, args).catch(e => setError(String(e))).finally(reload);
  };

  const search = (open: boolean) => { setSearching(open); onSearchOpenChange(open); };
  // Leaving the page closes the search as well.
  useEffect(() => () => onSearchOpenChange(false), [onSearchOpenChange]);

  const active = watches.filter(w => w.enabled).length;

  return (
    <Panel title="Fiyat Alarmları" className="shrink-0"
      hint={`${active} etkin · ${watches.length}/${MAX_WATCH_ITEMS} alarm · yaklaşık 90 saniyede bir kontrol edilir`}>
      <div className="mb-2 flex flex-wrap gap-2">
        <button type="button" className={BTN} disabled={active === 0} onClick={() => run("watchlist_check_now")}>Şimdi kontrol et</button>
        <button type="button" className={`${BTN} !border-orokin/60 text-orokin-bright`} aria-expanded={searching}
          disabled={!searching && watches.length >= MAX_WATCH_ITEMS} onClick={() => search(!searching)}>
          {searching ? "Aramayı kapat" : "+ Alarm Ekle"}
        </button>
      </div>
      {searching && onInspect && <ItemSearch items={wfmItems} onPick={item => { search(false); onInspect(item); }} />}
      {error && <p className="mb-2 text-12 text-danger" role="alert">{error}</p>}
      {watches.length === 0 && <Empty>Henüz alarm yok. Bir eşyanın piyasa penceresinden veya "+ Alarm Ekle" ile kurabilirsin.</Empty>}
      <ul>
        {watches.map(w => (
          <WatchRow key={w.id} item={w} onInspect={onInspect}
            onUpdate={(id, patch) => run("watchlist_update", { id, patch })}
            onRemove={id => run("watchlist_remove", { id })} />
        ))}
      </ul>
    </Panel>
  );
}
