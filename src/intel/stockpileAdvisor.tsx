// The eighth template of the market guide: dips to stock up on, peaks to sell into.
import { memo, useCallback, useMemo, useState } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import type { InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import PriceVolumeChart from "../shared/PriceVolumeChart";
import { counted, formatCompact, formatPlat } from "./helpers";
import { filterStockpileSignals, summarizeStockpileSignals, type StockpileFilter, type StockpileSort } from "./stockpileHelpers";
import { LAZY, Search, Select } from "./templates";
import type { MarketIntelReport, StockpileRow, StockpileSignal } from "./types";

type Inspect = (item: InspectedItem) => void;

const PAGE = 50;
/** As `MIN_SIGNAL_DAYS` in intel.rs. */
const MIN_DAYS = 5;
const COLUMNS = "grid grid-cols-[minmax(11rem,1.8fr)_9rem_repeat(2,minmax(5rem,1fr))_minmax(8rem,1.2fr)_minmax(5rem,1fr)_4.5rem] items-center gap-x-2 px-2";

const SIGNALS: Record<StockpileSignal, [string, string]> = {
  strongBuy: ["🔥 Strong Dip", "text-success"],
  buyDip: ["📈 Dip Zone", "text-void-teal"],
  sellPeak: ["🚀 Peak — Sell", "text-danger"],
  watchRise: ["↗ Rising Momentum", "text-warning"],
};

const CATEGORY_NAMES: Partial<Record<StockpileRow["category"], string>> = {
  primeSet: "Prime Set", primePart: "Prime Part", arcane: "Arcane", mod: "Mod", relic: "Relic",
};

const decimal = (n: number) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const plat = (n: number) => `${decimal(n)}p`;
const signedPct = (n: number) => `${n > 0 ? "+" : n < 0 ? "−" : ""}${decimal(Math.abs(n))}%`;

/** The order book of the form the figures are about: unranked, or intact. */
const inspected = (row: StockpileRow): InspectedItem => ({
  slug: row.slug,
  name: row.name,
  rank: row.category === "mod" || row.category === "arcane" ? 0 : null,
  subtype: row.category === "relic" ? "intact" : null,
});

/** Where the latest price lies between the lowest and the highest of the window. */
function RangeBar({ row }: { row: StockpileRow }) {
  const at = Math.min(Math.max(row.range_pos_pct, 0), 100);
  return (
    <div role="img" title={`Low ${plat(row.period_min)} · current ${plat(row.latest_price)} · peak ${plat(row.period_max)}`}
      aria-label={`Position in range ${decimal(at)}%: low ${plat(row.period_min)}, peak ${plat(row.period_max)}`}>
      {/* Inset by the dot's radius, so that it stays on the bar at both ends. */}
      <div className="h-1.5 rounded-full bg-linear-to-r from-success/60 via-border to-danger/60 px-1.25">
        <div className="relative h-full">
          <span className="absolute top-1/2 size-2.5 -translate-1/2 rounded-full bg-orokin-bright ring-2 ring-surface" style={{ left: `${at}%` }} />
        </div>
      </div>
      <div className="mt-1 flex justify-between text-10 leading-none text-muted">
        <span>{plat(row.period_min)}</span>
        <span>{plat(row.period_max)}</span>
      </div>
    </div>
  );
}

function Details({ row, onInspect }: { row: StockpileRow; onInspect: Inspect }) {
  return (
    <div className="mx-2 mb-2 space-y-2 rounded-6 border border-border/60 bg-white/3 p-2 text-11">
      <p>{row.signal_reason}</p>
      <PriceVolumeChart points={row.history} label={`${row.name} price and volume chart`} />
      <div className="flex flex-wrap items-center gap-2">
        <button className={BTN} title="Open the live order book; price alerts are set there too" onClick={() => onInspect(inspected(row))}>
          Live Market & Alert
        </button>
        <span className="text-muted tabular-nums">
          <span title="From the lowest price of the period to the 20th percentile of daily prices">
            Support band <b className="text-success">{plat(row.period_min)} – {plat(row.support_price)}</b>
          </span>
          {" · "}
          <span title="From the 80th percentile of daily prices to the highest price of the period">
            Resistance band <b className="text-danger">{plat(row.resistance_price)} – {plat(row.period_max)}</b>
          </span>
          {" · "}z {decimal(row.z_score)}
          {" · "}Volume trend {signedPct(row.vol_trend_pct)}
          {row.owned > 0 && ` · ${row.owned} owned (~${formatPlat(row.owned * row.latest_price)})`}
        </span>
      </div>
    </div>
  );
}

const Row = memo(function Row({ row, open, onToggle, onInspect }: {
  row: StockpileRow; open: boolean; onToggle: (name: string) => void; onInspect: Inspect;
}) {
  const [label, tone] = SIGNALS[row.signal] ?? SIGNALS.watchRise;
  return (
    <div role="rowgroup" className={`border-t border-border/40 ${LAZY}`}>
      <div role="row" className={`${COLUMNS} py-1.5 hover:bg-white/5`}>
        <span role="cell" className="flex flex-wrap items-center gap-1">
          <span className="font-semibold">{row.name}</span>
          <span className="text-10 text-muted">{CATEGORY_NAMES[row.category]}</span>
          {row.vaulted && <span className="orokin-badge text-vaulted">Vaulted</span>}
          {row.owned > 0 && <span className="orokin-badge text-owned" title="Copies in your inventory">×{row.owned}</span>}
        </span>
        <span role="cell"><span className={`orokin-badge whitespace-nowrap ${tone}`} title={row.signal_reason}>{label}</span></span>
        <span role="cell" className="text-right font-bold text-price-platinum">{plat(row.latest_price)}</span>
        <span role="cell" className="text-right">
          {plat(row.sma_price)}
          <span className={`block text-10 ${tone}`}>{signedPct(row.dev_pct)}</span>
        </span>
        <span role="cell"><RangeBar row={row} /></span>
        <span role="cell" className="text-right">
          {decimal(row.avg_daily_vol)}
          <span className="block text-10 text-muted" title="Volume in the second half of the period compared with the first">{signedPct(row.vol_trend_pct)}</span>
        </span>
        <span role="cell" className="text-right">
          <button className={BTN} aria-expanded={open} aria-label={`${row.name} chart`} onClick={() => onToggle(row.name)}>Chart</button>
        </span>
      </div>
      {open && <Details row={row} onInspect={onInspect} />}
    </div>
  );
});

export function StockpileAdvisor({ report, onInspect }: { report: MarketIntelReport; onInspect: Inspect }) {
  const rows = report.stockpile_signals;
  const summary = useMemo(() => summarizeStockpileSignals(rows), [rows]);
  const [filter, setFilter] = useState<StockpileFilter>(
    { query: "", signal: "all", category: "all", vaulted: "all", onlyOwned: false, sortBy: "deepestDip" });
  const [limit, setLimit] = useState(PAGE);
  const [open, setOpen] = useState<string | null>(null);
  // A refresh may leave nothing owned, and the disabled box could not be unticked.
  const onlyOwned = filter.onlyOwned && summary.ownedRows > 0;

  const shown = useMemo(() => filterStockpileSignals(rows, { ...filter, onlyOwned }), [rows, filter, onlyOwned]);
  const toggle = useCallback((name: string) => setOpen(current => (current === name ? null : name)), []);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<StockpileFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };
  const { bestDip, vaultedDip, bestPeak, ownedPeaks } = summary;
  const note = (row: StockpileRow | null) =>
    row ? `${plat(row.latest_price)} · ${signedPct(row.dev_pct)} vs average` : "no signal";

  return (
    <Panel title="Stockpile & Charts" hint={`${counted(shown.length, "signal")} · buy the dip, sell the peak`}>
      {report.window_days < 30 && (
        <p className="mb-2 rounded-6 border border-info/40 bg-info/10 px-3 py-1.5 text-11 text-info">
          For a more reliable dip/peak analysis, select the 30 Days period above.
        </p>
      )}
      <div className="mb-2 grid grid-cols-2 gap-2 min-[980px]:grid-cols-4">
        <Kpi label="Strongest Dip" value={bestDip?.name ?? "—"} tone="text-success" note={note(bestDip)}
          title="The item most clearly below its average for the period" />
        <Kpi label="Vaulted Dip Candidate" value={vaultedDip?.name ?? "—"} tone="text-vaulted" note={note(vaultedDip)}
          title="The best dip among items that can no longer be farmed" />
        <Kpi label="Strongest Peak to Sell" value={bestPeak?.name ?? "—"} tone="text-orokin-bright" note={note(bestPeak)}
          title="The item most clearly above its average for the period" />
        <Kpi label="My Items at Peak" value={formatCompact(ownedPeaks.length)} tone="text-owned"
          note={ownedPeaks.length > 0 ? `${ownedPeaks[0].name} · total ~${formatPlat(summary.ownedPeakValue)}` : "none of your items are at their peak"}
          title="Items you own that currently sell at their peak price" />
      </div>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select value={filter.signal} onChange={signal => change({ signal })} label="Signal" options={[
          ["all", "All"], ["strongBuy", SIGNALS.strongBuy[0]], ["buyDip", SIGNALS.buyDip[0]],
          ["sellPeak", SIGNALS.sellPeak[0]], ["watchRise", SIGNALS.watchRise[0]],
        ]} />
        <Select value={filter.category} onChange={category => change({ category })} label="Category" options={[
          ["all", "All categories"], ["primeSet", "Prime Set"], ["primePart", "Prime Part"], ["arcane", "Arcane"],
          ["mod", "Mod"], ["relic", "Relic"],
        ]} />
        <Select value={filter.vaulted} onChange={vaulted => change({ vaulted })} label="Status"
          options={[["all", "All statuses"], ["vaulted", "Vaulted"], ["open", "Unvaulted"]]} />
        <label className="flex items-center gap-1 text-12">
          <input type="checkbox" checked={onlyOwned} disabled={summary.ownedRows === 0}
            onChange={e => change({ onlyOwned: e.target.checked })} />
          My Inventory Only
        </label>
        <Search value={filter.query} onChange={query => change({ query })} label="Search item…" />
        <Select<StockpileSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sort" options={[
          ["deepestDip", "Deepest Dip"], ["highestPeak", "Highest Peak"], ["devPct", "Deviation from Average %"],
          ["volume", "Daily Volume"], ["price", "Price"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>
          {rows.length > 0 ? "No matching signals."
            : report.sampled_days < MIN_DAYS ? `Dip/peak analysis needs at least ${MIN_DAYS} days of price data; press Refresh to try again.`
              : "No item with enough sales deviates clearly from its average in this period."}
        </Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Dip and peak signals" className="min-w-200 text-12 tabular-nums">
            <div role="row" className={`${COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Item</span>
              <span role="columnheader">Signal</span>
              <span role="columnheader" className="text-right" title="Volume-weighted price of the last two days with sales">Current</span>
              <span role="columnheader" className="text-right" title="Average of the period's daily prices and the deviation from it">Period Avg.</span>
              <span role="columnheader" className="flex justify-between"><span>Low</span><span>Peak</span></span>
              <span role="columnheader" className="text-right" title="Average daily sales and their trend">Daily Volume</span>
              <span role="columnheader"><span className="sr-only">Details</span></span>
            </div>
            {shown.slice(0, limit).map(row => (
              <Row key={row.name} row={row} open={open === row.name} onToggle={toggle} onInspect={onInspect} />
            ))}
          </div>
        </div>
      )}
      {shown.length > limit && (
        <div className="mt-2 flex justify-center gap-2">
          <button className={BTN} onClick={() => setLimit(limit + PAGE)}>Show more (+{PAGE})</button>
          <button className={BTN} onClick={() => setLimit(shown.length)}>All ({shown.length})</button>
        </div>
      )}
      <p className="mt-2 text-10 text-muted">
        Signals are based on past sales and do not guarantee future prices. Mod and arcane prices are for rank 0, relic prices for Intact.
      </p>
    </Panel>
  );
}
