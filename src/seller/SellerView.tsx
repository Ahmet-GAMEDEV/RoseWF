import { memo, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "../constants/tauri";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useFlash } from "../shared/useFlash";
import { useWindowActive } from "../shared/useWindowActive";
import type { BuyConfig, BuyLine, DucatLine, KeepLine, Managed, Mode, Offer, OfferStage, Sale, SalesSummary, SellerState, SellLine, TradeCompleted } from "./types";
import { busyWhisper, buyerWhisper, detail, inviteWhisper, ItemName, KINDS, plural, signed, STRATEGIES, totalValue, TrendBadge, type InspectedItem } from "./lines";
import SellerSettings from "./SellerSettings";
import { BTN, CopyButton, NUM, PLAIN_VIEW, SortHeader, TH, Toolbar, useRows, type Columns, type View } from "./tableTools";
import {
  formatOfferAge, groupOffersByBuyer, nextActionableOffer, OFFER_STAGE_LABEL, offerStage, queueStats,
} from "./whisperQueue";
import { DEFAULT_TRADE_RESERVE } from "./configBackup";
import { applyPreset, detectActivePreset, TRADE_PRESETS } from "./presets";
import { createConfigTracker, type ConfigChange } from "./settingsDraft";

const MODES: { id: Mode; label: string; hint: string; active: string }[] = [
  { id: "stopped", label: "Stop", hint: "Does nothing. Open listings stay up.", active: "bg-white/12 text-foreground" },
  { id: "trial", label: "Trial", hint: "Decides and shows what it would do, without posting listings.", active: "bg-orokin text-background" },
  { id: "live", label: "Live", hint: "Posts, reprices and removes listings by itself.", active: "bg-success text-background" },
];

const TD = "border-t border-border/50 px-2 py-1.5 align-top";
const ROW = "transition-colors hover:bg-orokin/6";

type TableTab = "sell" | "waiting" | "ducats" | "kept" | "sales";
type Tab = TableTab | "log" | "settings";

/** Platinum per 100 ducats: the higher, the more the part is worth selling. */
const platPer100 = (d: DucatLine) => (d.platValue != null && d.ducats > 0 ? (d.platValue / d.ducats) * 100 : null);

const SELL_COLUMNS: Columns<SellLine> = {
  name: l => l.name, quantity: l => l.quantity, price: l => l.price, value: l => l.value, weekly: l => l.weekly,
};
const DUCAT_COLUMNS: Columns<DucatLine> = {
  name: d => d.name, quantity: d => d.quantity, ducats: d => d.ducats * d.quantity, ratio: platPer100,
};
const KEPT_COLUMNS: Columns<KeepLine> = { name: k => k.name, quantity: k => k.quantity, reason: k => k.reason };
const SALE_COLUMNS: Columns<Sale> = { at: s => Date.parse(s.at), player: s => s.player, platinum: s => s.platinum };

const sellTexts = (l: SellLine) => [l.name, l.reason];
const sellKind = (l: SellLine) => l.kind;
const ducatTexts = (d: DucatLine) => [d.name];
const keptTexts = (k: KeepLine) => [k.name, k.reason];
const saleTexts = (s: Sale) => [...s.items, s.player];

const NO_MATCH = "No rows match your search or filter.";

function SalesStats({ summary }: { summary: SalesSummary }) {
  const cards: [string, number, number, string?][] = [
    ["Today", summary.todayPlat, summary.todayCount, "By UTC day"],
    ["Last 7 days", summary.weekPlat, summary.weekCount, "Today and the previous 6 days (UTC)"],
    ["Total", summary.totalPlat, summary.totalCount, "Last 1000 recorded trades"],
  ];
  return (
    <div className="flex flex-wrap items-stretch gap-2 p-2 text-12">
      {cards.map(([label, plat, count, hint]) => (
        <div key={label} title={hint} className="min-w-28 rounded-6 border border-border bg-background px-3 py-2">
          <div className="text-11 text-muted">{label}</div>
          <div className={`text-13 font-semibold tabular-nums ${plat >= 0 ? "text-price-platinum" : "text-danger"}`}>{signed(plat)}</div>
          <div className="text-11 text-muted">{plural(count, "trade")}</div>
        </div>
      ))}
      {summary.topItems.length > 0 && (
        <div className="min-w-60 flex-1 rounded-6 border border-border bg-background px-3 py-2">
          <div className="text-11 text-muted">Top earners</div>
          <ol>
            {summary.topItems.map(item => (
              <li key={item.name} className="flex justify-between gap-3">
                <span className="break-all">{item.name} <span className="text-muted">×{item.count}</span></span>
                <span className="shrink-0 tabular-nums text-price-platinum">{item.platinum}p</span>
              </li>
            ))}
          </ol>
        </div>
      )}
    </div>
  );
}

function time(iso: string) {
  const d = new Date(iso);
  const clock = d.toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString()
    ? clock
    : `${d.toLocaleDateString("en-US", { day: "numeric", month: "short" })} ${clock}`;
}

function Metric({ label, value, tone, title }: { label: string; value: ReactNode; tone: string; title: string }) {
  return (
    <div className="rounded-8 border border-border bg-background/60 px-3 py-1" title={title}>
      <div className="orokin-eyebrow">{label}</div>
      <div className={`text-15 font-bold leading-1.25 tabular-nums ${tone}`}>{value}</div>
    </div>
  );
}

function TradeAllowance({ used, limit }: { used: number; limit: number }) {
  const full = limit > 0 && used >= limit;
  return (
    <div className="min-w-36" title="Trades used today (UTC)">
      <div className="flex justify-between gap-3 text-11">
        <span className="text-muted">Daily trades</span>
        <span className={`font-semibold tabular-nums ${full ? "text-warning" : ""}`}>{used}{limit > 0 ? `/${limit}` : " · unlimited"}</span>
      </div>
      {limit > 0 && (
        <div className="mt-1 h-1.5 overflow-hidden rounded-3 bg-white/8" role="progressbar" aria-label="Daily trades"
          aria-valuemin={0} aria-valuemax={limit} aria-valuenow={Math.min(used, limit)}>
          <div className={`h-full rounded-r-3 ${full ? "bg-warning" : "bg-void-teal"}`} style={{ width: `${Math.min(100, (used / limit) * 100)}%` }} />
        </div>
      )}
    </div>
  );
}

/** Net platinum of the UTC day, which purchases can take below zero. */
function DailyGoal({ plat, goal, reached }: { plat: number; goal: number; reached: boolean }) {
  const shown = Math.min(goal, Math.max(0, plat));
  return (
    <div className="min-w-36" title="Today's net platinum / daily goal (UTC)">
      <div className="flex justify-between gap-3 text-11">
        <span className="font-semibold tabular-nums">Today: {plat}/{goal}p</span>
        {reached && <span className="font-semibold text-success">✓ Goal reached!</span>}
      </div>
      <div className="mt-1 h-1.5 overflow-hidden rounded-3 bg-white/8" role="progressbar" aria-label="Daily platinum goal"
        aria-valuemin={0} aria-valuemax={goal} aria-valuenow={shown}>
        <div className={`h-full rounded-r-3 ${reached ? "bg-success" : "bg-orokin"}`} style={{ width: `${(shown / goal) * 100}%` }} />
      </div>
    </div>
  );
}

/** The automatic buyer's plan, and what it really has open. */
function BuyPanel({ lines, managed, config, onInspect }: {
  lines: BuyLine[]; managed: Managed[]; config: BuyConfig; onInspect?: (item: InspectedItem) => void;
}) {
  const open = new Map(managed.map(m => [m.key, m]));
  const planned = new Set(lines.map(l => l.key));
  const others = managed.filter(m => !planned.has(m.key));
  const total = lines.reduce((sum, l) => sum + l.bid * l.quantity, 0);
  const live = managed.reduce((sum, m) => sum + m.price * m.quantity, 0);
  return (
    <section className="orokin-card p-3" aria-label="Buy plan">
      <div className="mb-2 flex flex-wrap items-center gap-x-4 gap-y-1">
        <h2 className="text-13 font-bold text-orokin-bright">Buy Plan (Auto-Buyer · WTB)</h2>
        <div className="min-w-48 flex-1" title="Total of the planned buy orders / budget from the settings">
          <div className="flex justify-between gap-3 text-11">
            <span className="text-muted">Budget · {lines.length}/{config.maxOrders} orders</span>
            <span className="font-semibold tabular-nums">{total}/{config.maxBudget}p</span>
          </div>
          <div className="mt-1 h-1.5 overflow-hidden rounded-3 bg-white/8" role="progressbar" aria-label="Buy budget"
            aria-valuemin={0} aria-valuemax={config.maxBudget} aria-valuenow={Math.min(total, config.maxBudget)}>
            <div className="h-full rounded-r-3 bg-void-teal" style={{ width: `${Math.min(100, (total / config.maxBudget) * 100)}%` }} />
          </div>
        </div>
        <span className="text-11 text-muted">Live WTB: <strong className="tabular-nums text-foreground">{plural(managed.length, "order")},{live}p</strong></span>
      </div>
      <div className="max-h-60 overflow-auto">
        <Table empty={config.enabled ? "No profitable buying opportunities right now." : "Auto-buy is off. You can turn it on in the Settings tab."} head={<>
          <th className={TH}>Item</th><th className={`${TH} ${NUM}`}>Bid</th><th className={`${TH} ${NUM}`}>Competitor</th>
          <th className={`${TH} ${NUM}`}>Expected sale</th><th className={`${TH} ${NUM}`}>Net profit</th><th className={`${TH} ${NUM}`}>Weekly</th>
        </>}>
          {lines.map(l => (
            <tr key={l.key} className={ROW}>
              <td className={TD}>
                <div className="flex flex-wrap items-center gap-1.5 font-semibold">
                  <ItemName item={l} onInspect={onInspect} />
                  {open.has(l.key) && <span className="orokin-badge text-void-teal">live WTB ·{open.get(l.key)!.price}p</span>}
                </div>
                <div className="text-11 text-muted">{l.reason}</div>
              </td>
              <td className={`${TD} ${NUM} font-semibold text-price-platinum`} title={`Highest profitable bid: ${l.maxBid}p`}>{l.bid}p</td>
              <td className={`${TD} ${NUM} text-muted`}>{l.topCompetitorBid == null ? "–" : `${l.topCompetitorBid}p`}</td>
              <td className={`${TD} ${NUM} text-muted`} title={`Cheapest seller:${l.lowestAsk}p`}>{l.expectedSell.toFixed(1)}p</td>
              <td className={`${TD} ${NUM} font-semibold text-success`}>+{l.expectedProfit}p · {Math.round(l.marginPct)}%</td>
              <td className={`${TD} ${NUM} text-muted`}>{Math.round(l.weekly)}</td>
            </tr>
          ))}
        </Table>
      </div>
      {others.length > 0 && (
        <p className="mt-2 text-11 text-muted">Live WTB outside the plan:{others.map(m => `${m.name} (${m.price}p)`).join(", ")}</p>
      )}
    </section>
  );
}

const STAGE_TONE: Record<OfferStage, string> = {
  new: "text-orokin-bright",
  invited: "text-void-teal",
  busy: "text-info",
  countered: "text-warning",
  done: "text-muted",
};

const URGENCY_TONE = {
  fresh: "text-muted",
  warn: "text-warning",
  stale: "text-danger font-bold",
};

/** Smart whisper queue: groups multi-item buyers, tracks wait urgency and stages. */
function WhisperQueuePanel({ offers, visible, onStage, onDismiss, onNextInvite, onBlock }: {
  offers: Offer[];
  visible: boolean;
  onStage: (id: number, stage: OfferStage) => void;
  onDismiss: (id: number) => void;
  onNextInvite: () => void;
  onBlock: (player: string) => void;
}) {
  const windowActive = useWindowActive();
  const hasPending = offers.some(o => offerStage(o) !== "done");
  const [nowMs, setNowMs] = useState(Date.now);
  useActiveInterval(() => setNowMs(Date.now()), 15_000, windowActive && visible, hasPending);
  // The clock stood still while nothing was pending.
  useEffect(() => { if (hasPending) setNowMs(Date.now()); }, [hasPending]);

  const groups = useMemo(() => groupOffersByBuyer(offers, nowMs), [offers, nowMs]);
  const stats = useMemo(() => queueStats(offers, nowMs), [offers, nowMs]);
  const nextUp = useMemo(() => nextActionableOffer(offers), [offers]);

  const [copyFailed, showCopyFailed] = useFlash<true>(4000);
  // Marked only once the text really is on the clipboard.
  const copyAndStage = (text: string, ids: number[], stage: OfferStage) => {
    navigator.clipboard.writeText(text).then(
      () => { for (const id of ids) onStage(id, stage); },
      () => showCopyFailed(true),
    );
  };

  return (
    <section className="orokin-card p-3" aria-label="Buyer whisper queue">
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <h2 className="text-13 font-bold text-orokin-bright">Buyer Queue</h2>
        <span className="orokin-badge text-foreground">
          {stats.pending} pending{stats.pendingPlat > 0 ? ` · ${stats.pendingPlat}p` : ""}
        </span>
        {stats.invited > 0 && <span className="orokin-badge text-void-teal">{stats.invited} invited</span>}
        {stats.stale > 0 && <span className="orokin-badge text-danger">{stats.stale} overdue (&gt;4 min)</span>}
        {copyFailed && <span className="text-11 text-danger" role="alert">Could not copy to the clipboard, try again</span>}
        {nextUp && (
          <button type="button" onClick={onNextInvite}
            title={`Copy /invite for the acceptable buyer who has waited longest (${nextUp.from})`}
            className="ml-auto cursor-pointer rounded-6 border border-void-teal/60 bg-void-teal/15 px-2.5 py-1 text-11 font-bold text-void-teal hover:bg-void-teal/25">
            Invite next (/invite {nextUp.from})
          </button>
        )}
      </div>
      <ul className="flex max-h-56 flex-col gap-2 overflow-y-auto">
        {groups.map(group => {
          const pendingIds = group.offers.filter(o => offerStage(o) !== "done").map(o => o.id);
          const maxStrikes = Math.max(0, ...group.offers.map(o => o.lowballStrikes ?? 0));
          return (
            <li key={group.player}
              className={`rounded-6 border p-2 text-12 ${group.allDone ? "border-border/40 opacity-65" : group.urgency === "stale" ? "border-danger/50 bg-danger/5" : "border-border/70 bg-background/40"}`}>
              <div className="mb-1 flex flex-wrap items-center gap-2">
                <span className="font-bold text-orokin-bright">{group.player}</span>
                <span className="orokin-badge text-price-platinum">{group.bundleSummary}</span>
                {maxStrikes >= 2 && (
                  <span className="orokin-badge text-danger" title="This buyer has sent more than one lowball offer">
                    ⚠️ ×{maxStrikes} lowballs
                  </span>
                )}
                {!group.allDone && (
                  <span className={`text-11 tabular-nums ${URGENCY_TONE[group.urgency]}`}>
                    waiting: {formatOfferAge(group.maxAgeSec)}
                  </span>
                )}
                <div className="ml-auto flex items-center gap-1.5">
                  {group.offers.length > 1 && !group.allDone && (
                    <button type="button" className={BTN}
                      onClick={() => copyAndStage(group.bundleInvite, pendingIds, "invited")}>
                      Bulk /invite ({group.pendingCount})
                    </button>
                  )}
                  <button type="button" className={`${BTN} hover:border-danger/60 hover:text-danger`}
                    title={`Blacklist ${group.player} (silently block future whispers)`}
                    onClick={() => onBlock(group.player)}>
                    Block
                  </button>
                </div>
              </div>
              <div className="flex flex-col gap-1">
                {group.offers.map(o => {
                  const stage = offerStage(o);
                  return (
                    <div key={o.id} className="flex flex-wrap items-center gap-1.5 border-t border-border/30 pt-1 first:border-t-0 first:pt-0">
                      <span className="text-11 text-muted">{time(o.at)}</span>
                      <span className={`orokin-badge ${STAGE_TONE[stage]}`}>{OFFER_STAGE_LABEL[stage]}</span>
                      {o.item ? (
                        <>
                          <span className="font-semibold">{o.item}</span>
                          <span className="font-bold text-price-platinum">{o.price}p</span>
                        </>
                      ) : (
                        <span className="orokin-badge text-void-teal">In-game whisper</span>
                      )}
                      {o.listedPrice != null && o.diffPct != null && (
                        <span className={`orokin-badge ${o.diffPct < 0 ? "text-warning" : "text-success"}`}>
                          listed {o.listedPrice}p · {o.diffPct > 0 ? "+" : ""}{o.diffPct}%
                        </span>
                      )}
                      <TrendBadge line={o} />
                      <span className={`flex-1 ${o.accept ? "text-success" : "text-warning"}`}>{o.verdict}</span>
                      <button type="button" className={BTN}
                        onClick={() => copyAndStage(inviteWhisper(o.from), [o.id], "invited")}>
                        Invite
                      </button>
                      <CopyButton label="Reply" text={o.reply} />
                      <button type="button" className={BTN} title="Copy the “in a mission” message and mark the offer"
                        onClick={() => copyAndStage(busyWhisper(o.from), [o.id], "busy")}>
                        2 min
                      </button>
                      {o.counterReply && (
                        <button type="button" className={`${BTN} border-warning/60 text-warning`}
                          title="Copy the counteroffer whisper and mark the offer"
                          onClick={() => copyAndStage(o.counterReply!, [o.id], "countered")}>
                          Counteroffer
                        </button>
                      )}
                      {stage !== "done" && (
                        <button type="button" className={BTN} title="Mark as done"
                          onClick={() => onStage(o.id, "done")}>
                          Done
                        </button>
                      )}
                      <button type="button" className={BTN} onClick={() => onDismiss(o.id)}>Dismiss</button>
                    </div>
                  );
                })}
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function Table({ head, children, empty }: { head: ReactNode; children: ReactNode[]; empty: string }) {
  if (children.length === 0) return <p className="p-6 text-center text-muted">{empty}</p>;
  return (
    <table className="w-full border-collapse text-12">
      <thead><tr>{head}</tr></thead>
      <tbody>{children}</tbody>
    </table>
  );
}

type Props = {
  state: SellerState; onChanged: () => void; onInspect?: (item: InspectedItem) => void; onTrimUiMemory?: () => void;
  /** Off while another page is open: the view stays mounted, its clock stops. */
  visible: boolean;
};

function SellerView({ state, onChanged, onInspect, onTrimUiMemory, visible }: Props) {
  const [tab, setTab] = useState<Tab>("sell");
  const [confirming, setConfirming] = useState<"live" | "clear" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { plan, config } = state;
  const [lastTrade, setLastTrade] = useState<(TradeCompleted & { thankYou: string }) | null>(null);
  const [thankYouCopy, setThankYouCopy] = useState<"copied" | "failed" | null>(null);
  // Search, category and order are remembered per tab.
  const [views, setViews] = useState<Record<TableTab, View>>({
    sell: PLAIN_VIEW, waiting: PLAIN_VIEW, ducats: PLAIN_VIEW, kept: PLAIN_VIEW, sales: PLAIN_VIEW,
  });
  const setView = (id: TableTab) => (next: View) => setViews(all => ({ ...all, [id]: next }));
  const sellRows = useRows(plan?.sell ?? [], views.sell, sellTexts, SELL_COLUMNS, sellKind);
  const waitingRows = useRows(plan?.waiting ?? [], views.waiting, sellTexts, SELL_COLUMNS, sellKind);
  const ducatRows = useRows(plan?.ducats ?? [], views.ducats, ducatTexts, DUCAT_COLUMNS);
  const keptRows = useRows(plan?.kept ?? [], views.kept, keptTexts, KEPT_COLUMNS);
  const saleRows = useRows(state.sales, views.sales, saleTexts, SALE_COLUMNS);

  const copyThankYou = (text: string) =>
    navigator.clipboard.writeText(text).then(() => setThankYouCopy("copied"), () => setThankYouCopy("failed"));

  useEffect(() => {
    const unlisten = listen<TradeCompleted>(TAURI_EVENTS.TRADE_COMPLETED, ({ payload }) => {
      const { thankYou, autoCopy, copied } = payload;
      if (!thankYou) return;
      setLastTrade({ ...payload, thankYou });
      // The app may have written the clipboard itself; if not, try from here.
      setThankYouCopy(copied ? "copied" : null);
      if (autoCopy && !copied) void copyThankYou(thankYou);
    });
    return () => { unlisten.then(off => off()); };
  }, []);

  // The webview may refuse the clipboard while the game has focus: copy once the window is back.
  useEffect(() => {
    if (thankYouCopy !== "failed" || !lastTrade?.autoCopy) return;
    const retry = () => void copyThankYou(lastTrade.thankYou);
    window.addEventListener("focus", retry, { once: true });
    return () => window.removeEventListener("focus", retry);
  }, [thankYouCopy, lastTrade]);

  const run = useCallback((command: string, args?: Record<string, unknown>) => {
    setError(null);
    setConfirming(null);
    return invoke(command, args)
      .then(() => true, e => { setError(String(e)); return false; })
      .finally(onChanged);
  }, [onChanged]);
  const [tracker] = useState(() => createConfigTracker(config));
  useEffect(() => tracker.observe(config), [tracker, config]);
  const saveConfig = useCallback(async (change: ConfigChange) => {
    const saved = await run("seller_set_config", { config: tracker.apply(change) });
    if (!saved) tracker.reject();
    return saved;
  }, [run, tracker]);
  /** `lock` is what the button said, so a quick second click only repeats it. */
  const setLock = (slug: string, lock: boolean) => saveConfig(c => ({
    ...c, locked: lock ? [...new Set([...c.locked, slug])] : c.locked.filter(s => s !== slug),
  }));
  const chooseMode = (mode: Mode) => {
    if (mode === "live" && state.mode !== "live") setConfirming("live");
    else void run("seller_set_mode", { mode });
  };

  const listed = useMemo(() => new Set(state.managed.map(m => m.key)), [state.managed]);
  const ducats = useMemo(() => plan?.ducats.reduce((sum, d) => sum + d.ducats * d.quantity, 0) ?? 0, [plan]);
  const totals = useMemo(() => ({ sell: totalValue(plan?.sell ?? []), waiting: totalValue(plan?.waiting ?? []) }), [plan]);
  const shownError = error ?? state.error;
  const botOrders = state.managed.length + state.managedBuys.length;
  const buys = plan?.buy ?? [];
  const dailyGoal = config.dailyPlatGoal ?? 0;
  // As `effective_min_price` in planner.rs.
  const reserveFloor = Math.max(config.minPrice, (config.tradeReserve ?? DEFAULT_TRADE_RESERVE).minPrice);

  const lockButton = (slug: string, name: string) => {
    const locked = config.locked.includes(slug);
    return (
      <button className={BTN} onClick={() => setLock(slug, !locked)} aria-label={`${name}: ${locked ? "unlock" : "lock"}`}
        title={locked ? "Let the bot decide on this item again" : "Keep the bot from touching this item"}>
        {locked ? "Unlock" : "Lock"}
      </button>
    );
  };

  const sortHeader = (id: TableTab) => (column: string, label: string, numeric?: boolean, title?: string) => (
    <SortHeader column={column} label={label} numeric={numeric} title={title} view={views[id]} onChange={setView(id)} />
  );

  const sellTable = (id: "sell" | "waiting", lines: SellLine[], empty: string) => {
    const th = sortHeader(id);
    return (
    <Table empty={plan?.[id].length ? NO_MATCH : empty} head={<>
      {th("name", "Item")}{th("quantity", "Qty", true)}{th("price", "Price", true)}
      {th("value", "Actual sales", true, "Average of recent sales")}
      {th("weekly", "Weekly", true)}<th className={TH}>Reason</th><th className={TH} />
    </>}>
      {lines.map(l => (
        <tr key={l.key} className={ROW}>
          <td className={TD}>
            <div className="flex flex-wrap items-center gap-1.5 font-semibold">
              <ItemName item={l} onInspect={onInspect} />
              {listed.has(l.key) && <span className="orokin-badge text-void-teal">listed</span>}
              <TrendBadge line={l} />
            </div>
            <div className="text-11 text-muted">{detail(l)}</div>
          </td>
          <td className={`${TD} ${NUM}`}>{l.quantity}</td>
          <td className={`${TD} ${NUM} font-semibold text-price-platinum`}>{l.price}p</td>
          <td className={`${TD} ${NUM} text-muted`}>{l.value.toFixed(1)}p</td>
          <td className={`${TD} ${NUM} text-muted`}>{Math.round(l.weekly)}</td>
          <td className={`${TD} text-muted`}>
            {l.reason}
            {l.marginNote && <div className={l.trend === "falling" ? "text-danger" : "text-success"}>{l.marginNote}</div>}
            {l.buyer && (
              <div className="mt-1 flex flex-wrap items-center gap-2">
                <span className="orokin-badge text-success">{l.buyer.user} is offering {l.buyer.price}p now</span>
                <CopyButton label="Copy whisper" text={buyerWhisper(l, l.buyer)} />
              </div>
            )}
          </td>
          <td className={`${TD} text-right`}>{lockButton(l.slug, l.name)}</td>
        </tr>
      ))}
    </Table>
    );
  };

  const tabs: [Tab, string][] = [
    ["sell", `For sale${plan ? ` (${plan.sell.length})` : ""}`],
    ["waiting", `Queued${plan ? ` (${plan.waiting.length})` : ""}`],
    ["ducats", `Ducats${plan ? ` (${ducats})` : ""}`],
    ["kept", "Kept"],
    ["sales", "Sales"],
    ["log", "Log"],
    ["settings", "Settings"],
  ];

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 overflow-y-auto p-3">
      <section className="orokin-card flex flex-col gap-2 p-3">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <div className="flex gap-0.5 rounded-8 border border-border bg-background p-0.5" role="group" aria-label="Operating mode">
            {MODES.map(m => (
              <button key={m.id} title={m.hint} aria-pressed={state.mode === m.id} onClick={() => chooseMode(m.id)}
                className={`cursor-pointer rounded-6 px-3.5 py-1.5 text-13 font-bold transition-colors ${state.mode === m.id
                  ? m.active : "text-muted hover:bg-white/6"}`}>
                {m.label}
              </button>
            ))}
          </div>
          <TradeAllowance used={state.tradesToday} limit={config.dailyTrades} />
          {dailyGoal > 0 && (
            <DailyGoal plat={state.salesSummary.todayPlat} goal={dailyGoal} reached={state.dailyGoalReached ?? false} />
          )}
          {state.reserveActive && (
            <span className="orokin-badge text-orokin-bright" title="Trade reserve active: cheap listings stay closed until your trades reset (midnight UTC)">
              🛡️ {plural(Math.max(0, config.dailyTrades - state.tradesToday), "trade")} left: ≥{reserveFloor}p
            </span>
          )}
          {state.gameRunning && (
            <span className={`orokin-badge ${state.inMission ? "text-warning" : "text-void-teal"}`} title="According to EE.log">
              {state.inMission ? "In mission" : "Dojo · Orbiter"}
            </span>
          )}
          {state.inQuietHours && (
            <span className="orokin-badge text-info" title="Quiet hours active">
              🌙 Quiet hours
            </span>
          )}
          <div className="flex flex-wrap gap-2">
            <Metric label="Active listings" tone="text-void-teal" title="Listings managed by the bot / maximum open listings"
              value={`${state.managed.length}/${config.maxListings}`} />
            <Metric label="Total platinum" tone="text-price-platinum" title="Items for sale and queued"
              value={plan ? `${totals.sell + totals.waiting}p` : "–"} />
            <Metric label="Ducats" tone="text-ducat" title="Parts set aside for Baro's kiosk" value={plan ? ducats : "–"} />
          </div>
          {config.strategy !== "balanced" && (
            <span className="orokin-badge text-orokin-bright" title={STRATEGIES[config.strategy].hint}>
              ◈ {STRATEGIES[config.strategy].label}
            </span>
          )}
          <div className="ml-auto flex flex-wrap gap-2">
            <button className={BTN} disabled={state.mode === "stopped" || state.busy} onClick={() => run("seller_run_now")}>
              {state.busy ? "Calculating…" : "Calculate now"}
            </button>
            {botOrders > 0 && (
              <button className={BTN} onClick={() => setConfirming("clear")}>Remove the bot's listings</button>
            )}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-1.5 text-11" role="group" aria-label="Quick trade profiles">
          <span className="orokin-eyebrow mr-1">Profile</span>
          {(() => {
            const activePreset = detectActivePreset(config);
            return TRADE_PRESETS.map(p => (
              <button key={p.id} type="button" title={p.description} aria-pressed={activePreset === p.id}
                onClick={() => saveConfig(c => applyPreset(c, p.id))}
                className={`cursor-pointer rounded-full border px-2.5 py-0.5 font-semibold transition-colors ${activePreset === p.id
                  ? "border-orokin/70 bg-orokin/18 text-orokin-bright"
                  : "border-border text-muted hover:text-foreground"}`}>
                {p.shortLabel}
              </button>
            ));
          })()}
          <span className="ml-auto text-muted">
            {MODES.find(m => m.id === state.mode)?.hint}
            {plan ? <> · Inventory {time(plan.inventoryAt)}</> : null}
            {state.lastCycle ? <> · last decision {time(state.lastCycle)}</> : null}
          </span>
        </div>
      </section>

      {confirming === "live" && (
        <section className="flex flex-wrap items-center gap-3 rounded-8 border border-warning/60 bg-warning/10 p-3" role="alertdialog" aria-label="Confirm live mode">
          <p className="min-w-60 flex-1 text-12">
            The bot will post public listings on your warframe.market account
            {plan ? `: ${plural(plan.sell.length, "listing")} worth ${totals.sell}p under the current plan` : ""}.
            {config.autoBuy.enabled && ` Auto-buy is on: it will also post up to ${plural(config.autoBuy.maxOrders, "buy order")} with a budget of ${config.autoBuy.maxBudget}p.`} It
            never touches listings you posted by hand. You still make the in-game trades yourself.
          </p>
          <button className={`${BTN} !border-success/60 text-success`} onClick={() => run("seller_set_mode", { mode: "live" })}>Start live selling</button>
          <button className={BTN} onClick={() => setConfirming(null)}>Cancel</button>
        </section>
      )}
      {confirming === "clear" && (
        <section className="flex flex-wrap items-center gap-3 rounded-8 border border-danger/60 bg-danger/10 p-3" role="alertdialog" aria-label="Confirm removing listings">
          <p className="min-w-60 flex-1 text-12">{plural(botOrders, "listing")} posted by the bot{state.managedBuys.length > 0 && ` (including ${plural(state.managedBuys.length, "buy order")})`} will be deleted and the bot will stop. Your own listings stay up.</p>
          <button className={`${BTN} !border-danger/60 text-danger`} onClick={() => run("seller_clear_listings")}>Remove {plural(botOrders, "listing")}</button>
          <button className={BTN} onClick={() => setConfirming(null)}>Cancel</button>
        </section>
      )}
      {shownError && <p className="rounded-6 border border-danger/50 bg-danger/10 px-3 py-2 text-12 text-danger" role="alert">{shownError}</p>}

      {lastTrade && (
        <section className="flex flex-wrap items-center gap-2 rounded-8 border border-success/60 bg-success/10 px-3 py-2 text-12" aria-label="Thank-you for the last trade">
          <span className="font-semibold">Thank-you for the last trade</span>
          <span>{lastTrade.player}</span>
          <span className="text-price-platinum">{lastTrade.platinum > 0 ? "+" : ""}{lastTrade.platinum}p</span>
          <code className="min-w-40 flex-1 select-all break-all">{lastTrade.thankYou}</code>
          <span role="status" className={thankYouCopy === "failed" ? "text-warning" : "text-success"}>
            {thankYouCopy === "copied" ? "Copied to the clipboard" : thankYouCopy === "failed" ? "Could not copy, press the button" : ""}
          </span>
          <button className={BTN} onClick={() => copyThankYou(lastTrade.thankYou)}>Copy thank-you</button>
          <button className={BTN} onClick={() => setLastTrade(null)}>Close</button>
        </section>
      )}

      {state.offers.length > 0 && (
        <WhisperQueuePanel
          offers={state.offers}
          visible={visible}
          onStage={(id, stage) => run("seller_set_offer_stage", { id, stage })}
          onDismiss={id => run("seller_dismiss_offer", { id })}
          onNextInvite={() => run("seller_copy_next_invite")}
          onBlock={player => run("seller_block_buyer", { player })}
        />
      )}

      {(config.autoBuy.enabled || buys.length > 0 || state.managedBuys.length > 0) && (
        <BuyPanel lines={buys} managed={state.managedBuys} config={config.autoBuy} onInspect={onInspect} />
      )}

      <section className="orokin-card flex min-h-60 flex-1 flex-col overflow-hidden">
        <nav className="flex flex-wrap gap-1 border-b border-border px-2 pt-2" role="tablist">
          {tabs.map(([id, label]) => (
            <button key={id} role="tab" aria-selected={tab === id} onClick={() => setTab(id)}
              className={`cursor-pointer border-b-2 px-2.5 py-1.5 text-12 font-semibold ${tab === id ? "border-orokin text-orokin-bright" :"border-transparent text-muted hover:text-foreground"}`}>
              {label}
            </button>
          ))}
          {plan && (tab === "sell" || tab === "waiting") && (
            <span className="ml-auto self-center pr-2 text-12 text-muted">
              Total <strong className="text-price-platinum">{totals[tab]}p</strong>
            </span>
          )}
        </nav>
        {plan && (tab === "sell" || tab === "waiting") && <Toolbar view={views[tab]} onChange={setView(tab)} kinds={KINDS} />}
        {plan && tab === "kept" && <Toolbar view={views.kept} onChange={setView("kept")} />}
        {plan && tab === "ducats" && (
          <Toolbar view={views.ducats} onChange={setView("ducats")}>
            <CopyButton label="Copy list" title="For Baro's kiosk: the list as shown, in the order shown" disabled={ducatRows.length === 0}
              text={ducatRows.map(d => `${d.name} ×${d.quantity} (${d.ducats * d.quantity}D)`).join("\n")} />
          </Toolbar>
        )}
        {tab === "sales" && <Toolbar view={views.sales} onChange={setView("sales")} />}
        <div className="min-h-0 flex-1 overflow-y-auto" role="tabpanel">
          {!plan && ["sell", "waiting", "ducats", "kept"].includes(tab) && (
            <p className="p-6 text-center text-muted">
              {state.busy ? "Reading your inventory from FrameForge's local cache and checking the market. This can take up to a minute…" : "No plan yet. It appears here once you switch to Trial mode."}
            </p>
          )}
          {plan && tab === "sell" && sellTable("sell", sellRows, "Nothing worth selling right now.")}
          {plan && tab === "waiting" && sellTable("waiting", waitingRows, "Nothing queued, everything is listed.")}
          {plan && tab === "ducats" && (
            <Table empty={plan.ducats.length ? NO_MATCH : "No parts to turn into ducats."} head={<>
              {sortHeader("ducats")("name", "Part")}{sortHeader("ducats")("quantity", "Qty", true)}
              {sortHeader("ducats")("ducats", "Ducats", true)}
              {sortHeader("ducats")("ratio", "p/100d", true, "Platinum per 100 ducats: when high, selling may be more profitable")}
              <th className={TH} />
            </>}>
              {ducatRows.map(d => (
                <tr key={d.slug} className={ROW}>
                  <td className={`${TD} font-semibold`}><ItemName item={d} onInspect={onInspect} /></td>
                  <td className={`${TD} ${NUM}`}>{d.quantity}</td>
                  <td className={`${TD} ${NUM} text-ducat`}>{d.ducats * d.quantity}</td>
                  <td className={`${TD} ${NUM} text-muted`}>{platPer100(d) == null ? "–" : `${platPer100(d)!.toFixed(1)}p`}</td>
                  <td className={`${TD} text-right`}>{lockButton(d.slug, d.name)}</td>
                </tr>
              ))}
            </Table>
          )}
          {plan && tab === "kept" && (
            <Table empty={plan.kept.length ? NO_MATCH : "No items set aside."} head={<>
              {sortHeader("kept")("name", "Item")}{sortHeader("kept")("quantity", "Qty", true)}
              {sortHeader("kept")("reason", "Reason")}<th className={TH} />
            </>}>
              {keptRows.map(k => (
                <tr key={`${k.slug}${k.reason}`} className={ROW}>
                  <td className={`${TD} font-semibold`}><ItemName item={k} onInspect={onInspect} /></td>
                  <td className={`${TD} ${NUM}`}>{k.quantity}</td>
                  <td className={`${TD} text-muted`}>{k.reason}</td>
                  <td className={`${TD} text-right`}>{config.locked.includes(k.slug) && lockButton(k.slug, k.name)}</td>
                </tr>
              ))}
            </Table>
          )}
          {tab === "sales" && <SalesStats summary={state.salesSummary} />}
          {tab === "sales" && (
            <Table empty={state.sales.length ? NO_MATCH : "Trades you make while the app is open are listed here."} head={<>
              {sortHeader("sales")("at", "Time")}<th className={TH}>You gave</th>
              {sortHeader("sales")("player", "Player")}{sortHeader("sales")("platinum", "Platinum", true)}<th className={TH} />
            </>}>
              {saleRows.map(s => (
                <tr key={`${s.at}${s.player}`} className={ROW}>
                  <td className={`${TD} text-muted`}>{time(s.at)}</td>
                  <td className={TD}>{s.items.join(", ") || "–"}</td>
                  <td className={TD}>{s.player}</td>
                  <td className={`${TD} ${NUM} ${s.platinum >= 0 ? "text-success" : "text-danger"}`}>{s.platinum > 0 ? "+" : ""}{s.platinum}p</td>
                  <td className={`${TD} text-right`}>
                    {s.thankYou && <CopyButton label="Copy thank-you" text={s.thankYou} />}
                  </td>
                </tr>
              ))}
            </Table>
          )}
          {tab === "log" && (
            <ul className="p-2 text-12">
              {state.log.length === 0 && <li className="p-4 text-center text-muted">No log entries yet.</li>}
              {state.log.map(l => (
                <li key={l.id} className="flex gap-2 px-1 py-0.5">
                  <span className="shrink-0 text-muted tabular-nums">{time(l.at)}</span>
                  <span className={l.level === "error" ? "text-danger" : l.level === "warn" ? "text-warning" : l.level === "sale" ? "text-success" : ""}>{l.text}</span>
                </li>
              ))}
            </ul>
          )}
          {tab === "settings" && <SellerSettings config={config} onSave={saveConfig} onTrimUiMemory={onTrimUiMemory} />}
        </div>
      </section>
    </div>
  );
}

// The page stays mounted, but its tables are not redrawn for snapshots nobody can
// see: becoming visible is itself a change, and brings the newest state along.
export default memo(SellerView, (a, b) =>
  (!a.visible && !b.visible)
  || (a.visible === b.visible && a.state === b.state && a.onChanged === b.onChanged
    && a.onInspect === b.onInspect && a.onTrimUiMemory === b.onTrimUiMemory));
