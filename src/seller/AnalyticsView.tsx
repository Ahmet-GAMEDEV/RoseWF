import { memo, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useWindowActive } from "../shared/useWindowActive";
import { Empty, Kpi, Panel } from "./cards";
import { downloadCsv, planToCsv, salesToCsv } from "./exportCsv";
import { buildFifoLedger, computePortfolioLiquidity, computeSessionStats, type MatchedFlip, type OpenLot } from "./fifoLedger";
import { BTN, NUM, TH } from "./tableTools";
import { planLines } from "./insights";
import { KINDS, lineValue, plural, signed, totalValue } from "./lines";
import type { DailyStat, Plan, Sale, SalesSummary, SellLine, TopSoldItem } from "./types";

const tone = (platinum: number) => (platinum >= 0 ? "text-price-platinum" : "text-danger");

/** Unit costs can be fractions; one decimal is plenty. */
const round1 = (n: number) => Math.round(n * 10) / 10;
const signedPlat = (platinum: number) => signed(round1(platinum));
const percentText = (n: number) => `${Math.round(n)}%`;
const holdText = (hours: number) =>
  hours < 1 ? `${Math.round(hours * 60)} min` : hours < 48 ? `${round1(hours)} h` : plural(round1(hours / 24), "day");
const dateText = (iso: string) => new Date(iso).toLocaleDateString("en-US", { day: "2-digit", month: "2-digit", year: "numeric" });
const timeText = (iso: string) => new Date(iso).toLocaleString("en-US", { dateStyle: "short", timeStyle: "short" });

/** The series is in UTC days, so it is formatted in UTC too. */
const dayName = (date: string, month: "2-digit" | "long") =>
  new Date(`${date}T00:00:00Z`).toLocaleDateString("en-US", { day: "numeric", month,timeZone: "UTC" });

const PLOT_TOP = 18;
const PLOT_HEIGHT = 150;
const HEIGHT = PLOT_TOP + PLOT_HEIGHT + 40;

function DailyChart({ series }: { series: DailyStat[] }) {
  if (series.length === 0) return null;
  const high = Math.max(0, ...series.map(d => d.platinum));
  const low = Math.min(0, ...series.map(d => d.platinum));
  const span = high - low || 1;
  const y = (platinum: number) => PLOT_TOP + ((high - platinum) / span) * PLOT_HEIGHT;
  const zero = y(0);
  const column = 100 / series.length;
  const marks = [...new Set([high, 0, low])];

  return (
    <div className="flex gap-1">
      <div className="relative w-10 shrink-0 text-10 text-muted tabular-nums" style={{ height: HEIGHT }} aria-hidden="true">
        {marks.map(v => <span key={v} className="absolute right-0 -translate-y-1/2" style={{ top: y(v) }}>{v}p</span>)}
      </div>
      <svg width="100%" height={HEIGHT} className="min-w-0 flex-1 overflow-visible" role="img" aria-label="Net platinum of the last 14 days">
        <defs>
          <linearGradient id="gain" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="var(--color-orokin-bright)" />
            <stop offset="1" stopColor="var(--color-success)" />
          </linearGradient>
        </defs>
        {marks.map(v => (
          <line key={v} x1="0" x2="100%" y1={y(v)} y2={y(v)}
            stroke={v === 0 ? "var(--color-border-strong)" : "var(--color-border)"} strokeDasharray={v === 0 ? undefined : "3 4"} />
        ))}
        {series.map((d, i) => {
          const gain = d.platinum > 0;
          const height = d.platinum === 0 ? 0 : Math.max(2, Math.abs(y(d.platinum) - zero));
          const x = `${(i + 0.2) * column}%`;
          const width = `${column * 0.6}%`;
          const fill = gain ? "url(#gain)" : "var(--color-danger)";
          const foot = Math.min(4, height);
          const middle = `${(i + 0.5) * column}%`;
          return (
            <g key={d.date} className="group">
              <title>{`${dayName(d.date, "long")} (UTC): ${signed(d.platinum)} · ${plural(d.count, "trade")}`}</title>
              {/* The whole column answers the pointer, not just the bar. */}
              <rect x={`${i * column}%`} y="0" width={`${column}%`} height={HEIGHT} fill="transparent" className="group-hover:fill-white/6" />
              {height > 0 && <>
                <rect x={x} width={width} y={gain ? zero - height : zero} height={height} rx="4" fill={fill} />
                {/* Squares off the end that sits on the zero line. */}
                <rect x={x} width={width} y={gain ? zero - foot : zero} height={foot}
                  fill={gain ? "var(--color-success)" : fill} />
              </>}
              <text x={middle} y={HEIGHT - 18} textAnchor="middle" fontSize="10"
                fill={i === series.length - 1 ? "var(--color-foreground)" : "var(--color-muted)"}>
                {dayName(d.date, "2-digit")}
              </text>
              {i === series.length - 1 && (
                <text x={middle} y={HEIGHT - 5} textAnchor="middle" fontSize="10" fill="var(--color-muted)">today</text>
              )}
            </g>
          );
        })}
      </svg>
    </div>
  );
}

function Categories({ lines, planned }: { lines: SellLine[]; planned: boolean }) {
  const rows = useMemo(() => {
    const sums = new Map<keyof typeof KINDS, number>();
    for (const line of lines) sums.set(line.kind, (sums.get(line.kind) ?? 0) + lineValue(line));
    const all = [...sums.values()].reduce((a, b) => a + b, 0);
    return [...sums]
      .sort((a, b) => b[1] - a[1])
      .map(([kind, platinum]) => ({ kind, platinum, share: all ? (platinum / all) * 100 : 0 }));
  }, [lines]);

  if (rows.length === 0) return <Empty>{planned ? "No items for sale in the plan." : "The breakdown appears here once the plan is ready."}</Empty>;
  return (
    <ul className="flex flex-col gap-2">
      {rows.map(r => (
        <li key={r.kind} className="text-12">
          <div className="flex justify-between gap-2">
            <span className="font-semibold">{KINDS[r.kind]}</span>
            <span className="tabular-nums text-muted"><span className="text-price-platinum">{r.platinum}p</span> · {Math.round(r.share)}%</span>
          </div>
          <div className="mt-1 h-1.5 overflow-hidden rounded-3 bg-white/6">
            <div className="h-full rounded-r-3 bg-void-teal" style={{ width: `${r.share}%` }} />
          </div>
        </li>
      ))}
    </ul>
  );
}

const MEDALS = ["text-rarity-gold", "text-rarity-silver", "text-rarity-bronze"];

function Leaders({ items }: { items: TopSoldItem[] }) {
  if (items.length === 0) return <Empty>Appears here after your first sale.</Empty>;
  const most = Math.max(1, ...items.map(i => i.platinum));
  return (
    <ol className="flex flex-col gap-2">
      {items.map((item, i) => (
        <li key={item.name} className="flex items-center gap-2 text-12">
          <span className={`flex size-6 shrink-0 items-center justify-center rounded-full border border-current text-11 font-bold ${MEDALS[i] ?? "text-muted"}`}>
            {i + 1}
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex justify-between gap-2">
              <span className="truncate font-semibold" title={item.name}>{item.name} <span className="font-normal text-muted">×{item.count}</span></span>
              <span className="shrink-0 tabular-nums text-price-platinum">{item.platinum}p</span>
            </div>
            <div className="mt-1 h-1 overflow-hidden rounded-3 bg-white/6">
              <div className="h-full rounded-r-3 bg-orokin" style={{ width: `${(item.platinum / most) * 100}%` }} />
            </div>
          </div>
        </li>
      ))}
    </ol>
  );
}

/** `YYYY-MM-DD`, for file names. */
const today = () => new Date().toISOString().slice(0, 10);

function TradeSummary({ summary: s }: { summary: SalesSummary }) {
  const average = (platinum: number, count: number) => (count ? `${Math.round((platinum / count) * 10) / 10}p` : "–");
  return (
    <p className="text-12 text-muted tabular-nums">
      Average per sale <strong className="text-price-platinum">{average(s.soldPlat, s.soldCount)}</strong>
      {" "}· Gross sales <strong className="text-price-platinum">{s.soldPlat}p</strong> ({plural(s.soldCount, "trade")})
      {" "}· Purchases <strong className="text-danger">{s.boughtPlat}p</strong> ({plural(s.boughtCount, "trade")})
    </p>
  );
}

/** The clock runs here alone, so that a new minute redraws one line and not the tables. */
function SessionStrip({ sales, start }: { sales: Sale[]; start: number }) {
  const active = useWindowActive();
  const [now, setNow] = useState(Date.now);
  useActiveInterval(() => setNow(Date.now()), 60_000, active);
  // A new sale counts at once, not from the next minute.
  useEffect(() => setNow(Date.now()), [sales]);
  const session = useMemo(() => computeSessionStats(sales, start, now), [sales, start, now]);
  return (
    <p className="text-12 text-muted tabular-nums" title="Since the app was opened. The hourly rate is calculated after the first 5 minutes and at least one trade.">
      This session: <strong className={tone(session.netPlat)}>{signed(session.netPlat)}</strong> · {plural(session.tradeCount, "trade")}
      {session.platPerHour !== null && <> · <strong className={tone(session.platPerHour)}>~{Math.round(session.platPerHour)}p/hour</strong></>}
    </p>
  );
}

function Liquidity({ plan }: { plan: Plan | null }) {
  const l = useMemo(() => computePortfolioLiquidity(plan), [plan]);
  if (l.totalPlat === 0) return <Empty>{plan ? "No items for sale in the plan." : "The breakdown appears here once the plan is ready."}</Empty>;
  const tiers = [
    { label: "Fast Cash", rule: "35+ sales a week", plat: l.fastPlat, count: l.fastCount, pct: l.fastPct, bar: "bg-void-teal", text: "text-void-teal" },
    { label: "Medium", rule: "10–35 sales a week", plat: l.mediumPlat, count: l.mediumCount, pct: l.mediumPct, bar: "bg-orokin", text: "text-orokin" },
    { label: "Slow", rule: "fewer than 10 sales a week", plat: l.slowPlat, count: l.slowCount, pct: l.slowPct, bar: "bg-muted", text: "text-muted" },
  ];
  return (
    <div className="flex flex-col gap-3 tabular-nums">
      <div className="flex h-3 overflow-hidden rounded-3 bg-white/6" role="img"
        aria-label={tiers.map(t => `${t.label} ${percentText(t.pct)}`).join(", ")}>
        {tiers.map(t => t.plat > 0 && (
          <div key={t.label} className={t.bar} style={{ width: `${t.pct}%` }} title={`${t.label}: ${t.plat}p · ${percentText(t.pct)}`} />
        ))}
      </div>
      <ul className="grid gap-2 sm:grid-cols-3">
        {tiers.map(t => (
          <li key={t.label} className="min-w-0 text-12">
            <div className={`flex items-center gap-1.5 font-semibold ${t.text}`}>
              <span className={`size-2 shrink-0 rounded-full ${t.bar}`} aria-hidden="true" />{t.label}
            </div>
            <div><span className="text-price-platinum">{t.plat}p</span> <span className="text-muted">· {percentText(t.pct)} · {plural(t.count, "item")}</span></div>
            <div className="text-11 text-muted">{t.rule}</div>
          </li>
        ))}
      </ul>
      <div>
        <span className="orokin-badge text-void-teal" title="If you sell one copy to each waiting buyer at the buyer's price">
          Instant cash from buyers:{l.instantBuyerPlat}p
        </span>
      </div>
    </div>
  );
}

function Stat({ label, value, note, tone: color = "text-foreground", title }: {
  label: string; value: string; note?: string; tone?: string; title?: string;
}) {
  return (
    <div className="min-w-0 rounded-6 border border-border bg-white/4 px-2.5 py-2" title={title}>
      <div className="text-11 text-muted">{label}</div>
      <div className={`truncate text-16 font-bold tabular-nums ${color}`}>{value}</div>
      {note && <div className="truncate text-11 text-muted">{note}</div>}
    </div>
  );
}

const TD = "px-2 py-1";
const Head = ({ columns }: { columns: string[] }) => (
  <thead><tr>{columns.map((c, i) => <th key={c} className={`${TH} ${i ? NUM : ""}`}>{c}</th>)}</tr></thead>
);

const FlipTable = ({ flips }: { flips: MatchedFlip[] }) => (
  <table className="w-full min-w-150 text-12">
    <Head columns={["Item", "Qty", "Bought", "Sold", "Net Profit", "ROI", "Held"]} />
    <tbody>
      {flips.map((f, i) => (
        <tr key={i} className="border-b border-border/40" title={`Bought: ${timeText(f.boughtAt)} · Sold: ${timeText(f.soldAt)}`}>
          <td className={`${TD} font-semibold`}>{f.item}</td>
          <td className={`${TD} ${NUM}`}>{f.qty}</td>
          <td className={`${TD} ${NUM}`}>{round1(f.buyTotal)}p</td>
          <td className={`${TD} ${NUM}`}>{round1(f.sellTotal)}p</td>
          <td className={`${TD} ${NUM} font-semibold ${tone(f.netProfit)}`}>{signedPlat(f.netProfit)}</td>
          <td className={`${TD} ${NUM} ${tone(f.netProfit)}`}>{percentText(f.roiPct)}</td>
          <td className={`${TD} ${NUM} text-muted`}>{holdText(f.holdHours)}</td>
        </tr>
      ))}
    </tbody>
  </table>
);

const LotTable = ({ lots }: { lots: OpenLot[] }) => (
  <table className="w-full min-w-120 text-12">
    <Head columns={["Item", "Qty", "Unit Cost", "Total Cost", "Date"]} />
    <tbody>
      {lots.map((l, i) => (
        <tr key={i} className="border-b border-border/40">
          <td className={`${TD} font-semibold`}>{l.item}</td>
          <td className={`${TD} ${NUM}`}>{l.qty}</td>
          <td className={`${TD} ${NUM}`}>{round1(l.unitCost)}p</td>
          <td className={`${TD} ${NUM} text-price-platinum`}>{round1(l.totalCost)}p</td>
          <td className={`${TD} ${NUM} text-muted`} title={timeText(l.boughtAt)}>{dateText(l.boughtAt)}</td>
        </tr>
      ))}
    </tbody>
  </table>
);

function FlipLedger({ sales }: { sales: Sale[] }) {
  const ledger = useMemo(() => buildFifoLedger(sales), [sales]);
  const [tab, setTab] = useState<"flips" | "lots">("flips");
  const { flips, openLots } = ledger;
  const skipped = ledger.skippedBundles > 0 && (
    <p className="mt-2 text-11 text-muted">
      {plural(ledger.skippedBundles, "platinum trade")} left out: the price per item is unknown for bundle trades and trades without recorded items.
    </p>
  );
  if (flips.length === 0 && openLots.length === 0) {
    return <><Empty>When you buy and sell the same item, your FIFO net profit is calculated here automatically.</Empty>{skipped}</>;
  }
  const tabs = [["flips", `Matched Flips (${flips.length})`], ["lots", `Open Purchase Lots (${openLots.length})`]] as const;
  const some = flips.length > 0;
  return (
    <>
      <div className="grid grid-cols-2 gap-2 lg:grid-cols-4">
        <Stat label="Realized Net Flip Profit" value={some ? signedPlat(ledger.realizedProfit) : "–"} tone={some ? tone(ledger.realizedProfit) : undefined}
          note={some ? `${round1(ledger.totalCost)}p bought → ${round1(ledger.totalRevenue)}p sold` : "No matches yet"} />
        <Stat label="Average ROI" value={some ? percentText(ledger.avgRoiPct) : "–"} tone={some ? tone(ledger.avgRoiPct) : undefined}
          note={some ? `Average hold ${holdText(ledger.avgHoldHours)}` : undefined} title="Total profit / total purchase cost" />
        <Stat label="Profitable Flip Rate" value={some ? percentText(ledger.winRatePct) : "–"}
          note={some ? `${ledger.winCount} profitable · ${ledger.lossCount} at a loss` : undefined} />
        <Stat label="Open Purchase Cost" value={`${round1(ledger.openCostTotal)}p`} tone="text-orokin-bright"
          note={`${plural(openLots.length, "lot")} waiting to be sold`} title="Cost of copies bought but not sold yet" />
      </div>
      <div className="mt-3 flex flex-wrap gap-1 border-b border-border" role="tablist" aria-label="Flip ledger">
        {tabs.map(([id, label]) => (
          <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)}
            className={`cursor-pointer border-b-2 px-2.5 py-1.5 text-12 font-semibold ${tab === id ? "border-orokin text-orokin-bright" : "border-transparent text-muted hover:text-foreground"}`}>
            {label}
          </button>
        ))}
      </div>
      <div className="max-h-80 overflow-auto" role="tabpanel">
        {tab === "flips"
          ? some ? <FlipTable flips={flips} /> : <Empty>A match appears here when you sell an item you bought.</Empty>
          : openLots.length > 0 ? <LotTable lots={openLots} /> : <Empty>No purchases waiting to be sold.</Empty>}
      </div>
      {skipped}
    </>
  );
}

function AnalyticsView({ plan, salesSummary: s, sessionStart }: {
  plan: Plan | null; salesSummary: SalesSummary;
  /** When the app was launched. This module loads later, so it cannot tell. */
  sessionStart: number;
}) {
  const lines = useMemo(() => planLines(plan), [plan]);
  const [sales, setSales] = useState<Sale[] | null>(null);
  const [salesError, setSalesError] = useState<string | null>(null);
  // `s` only changes identity when its numbers do (App's keepSame). Its totalCount
  // alone is not enough: that stops at the 1000 trades the backend keeps.
  useEffect(() => {
    let current = true;
    invoke<Sale[]>("seller_all_sales").then(
      all => { if (current) { setSales(all); setSalesError(null); } },
      e => { if (current) setSalesError(String(e)); },
    );
    return () => { current = false; };
  }, [s]);
  const [exportError, setExportError] = useState<string | null>(null);
  const exportSales = () => {
    setExportError(null);
    invoke<Sale[]>("seller_all_sales")
      .then(sales => downloadCsv(`rosewf-sales-${today()}.csv`, salesToCsv(sales)))
      .catch(e => setExportError(String(e)));
  };
  const portfolio = useMemo(() => ({
    platinum: totalValue(lines),
    ducats: plan?.ducats.reduce((sum, d) => sum + d.ducats * d.quantity, 0) ?? 0,
  }), [plan, lines]);

  return (
    <div className="flex h-full flex-col gap-3 overflow-y-auto p-3">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
        <div className="flex flex-col gap-0.5">
          {sales && <SessionStrip sales={sales} start={sessionStart} />}
          <TradeSummary summary={s} />
        </div>
        <div className="flex flex-wrap gap-2">
          <button type="button" className={BTN} disabled={s.totalCount === 0} onClick={exportSales}>Download trades (CSV)</button>
          <button type="button" className={BTN} disabled={lines.length === 0}
            onClick={() => plan && downloadCsv(`rosewf-plan-${today()}.csv`, planToCsv(plan))}>
            Download plan (CSV)
          </button>
        </div>
        {exportError && <p className="w-full text-12 text-danger" role="alert">{exportError}</p>}
      </div>

      <div className="grid shrink-0 grid-cols-2 gap-3 lg:grid-cols-4">
        <Kpi label="Today" value={signed(s.todayPlat)} tone={tone(s.todayPlat)} note={plural(s.todayCount, "trade")} title="By UTC day" />
        <Kpi label="Last 7 days" value={signed(s.weekPlat)} tone={tone(s.weekPlat)} note={plural(s.weekCount, "trade")} title="Today and the previous 6 days (UTC)" />
        <Kpi label="Total net earnings" value={signed(s.totalPlat)} tone={tone(s.totalPlat)} note={plural(s.totalCount, "trade")} title="Last 1000 recorded trades" />
        <Kpi label="Active portfolio" value={plan ? `${portfolio.platinum}p` : "–"} tone="text-orokin-bright"
          note={plan ? <><span className="text-ducat">{portfolio.ducats}</span> Baro ducats</> : "Waiting for the plan"}
          title="Total of items for sale and queued" />
      </div>

      <Panel title="14-Day Platinum" hint="Daily net (purchases deducted), by UTC day" className="shrink-0">
        <DailyChart series={s.dailySeries} />
        {s.dailySeries.every(d => d.count === 0) && <Empty>No trades in the last 14 days.</Empty>}
        <details className="mt-1 text-11 text-muted">
          <summary className="cursor-pointer hover:text-foreground">Show as table</summary>
          <table className="mt-1 w-full max-w-90 tabular-nums">
            <thead><tr className="text-left"><th>Day</th><th className="text-right">Platinum</th><th className="text-right">Trades</th></tr></thead>
            <tbody>
              {s.dailySeries.map(d => (
                <tr key={d.date}><td>{dayName(d.date, "long")}</td><td className="text-right">{signed(d.platinum)}</td><td className="text-right">{d.count}</td></tr>
              ))}
            </tbody>
          </table>
        </details>
      </Panel>

      <Panel title="FIFO Profit/Loss Ledger (Flip P&L)" hint="Each sale is matched with the oldest purchase of the same item" className="shrink-0">
        {salesError && <p className="mb-2 text-12 text-danger" role="alert">Could not load the trade history: {salesError}</p>}
        {sales ? <FlipLedger sales={sales} /> : !salesError && <Empty>Loading trade history…</Empty>}
      </Panel>

      <Panel title="Portfolio Liquidity" hint="For sale + queued, by weekly sales" className="shrink-0">
        <Liquidity plan={plan} />
      </Panel>

      <div className="grid shrink-0 gap-3 md:grid-cols-2">
        <Panel title="Portfolio Breakdown" hint="For sale + queued, by platinum"><Categories lines={lines} planned={plan !== null} /></Panel>
        <Panel title="Top 5 Earning Items" hint="Recorded trades"><Leaders items={s.topItems} /></Panel>
      </div>
    </div>
  );
}

export default memo(AnalyticsView);
