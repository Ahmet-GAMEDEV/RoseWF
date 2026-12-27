// The seventh template of the market guide: a prime set against its parts.
import { memo, useCallback, useMemo, useState } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import type { InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import { counted, formatCompact, formatPlat } from "./helpers";
import { filterSetArbitrage, summarizeSetArbitrage, type SetArbitrageFilter, type SetArbitrageSort } from "./setHelpers";
import { LAZY, Search, Select } from "./templates";
import type { LiquidityTier, MarketIntelReport, SetArbitrageRow, SetVerdict } from "./types";

type Inspect = (item: InspectedItem) => void;

const PAGE = 50;
const COLUMNS = "grid grid-cols-[minmax(11rem,1.8fr)_7.5rem_repeat(3,minmax(5rem,1fr))_minmax(7rem,1fr)_4.5rem] items-center gap-x-2 px-2";

const VERDICTS: Record<SetVerdict, [string, string]> = {
  assemble: ["Assemble & Sell", "text-void-teal"],
  partOut: ["Part Out & Sell", "text-orokin"],
  fair: ["Balanced", "text-muted"],
};

const LIQUIDITY: Record<LiquidityTier, [string, string]> = {
  high: ["High", "text-void-teal"],
  medium: ["Medium", "text-info"],
  low: ["Low", "text-warning"],
};

const decimal = (n: number) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const plat = (n: number) => `${decimal(n)}p`;
const signed = (n: number) => `${n > 0 ? "+" : ""}${plat(n)}`;

function Details({ row, onInspect }: { row: SetArbitrageRow; onInspect: Inspect }) {
  return (
    <div className="mx-2 mb-2 rounded-6 border border-border/60 bg-white/3 p-2 text-11">
      <table className="w-full tabular-nums">
        <thead className="text-muted">
          <tr>
            <th className="text-left font-semibold">Part</th>
            <th className="text-right font-semibold">Qty</th>
            <th className="text-right font-semibold">Unit Price</th>
            <th className="text-right font-semibold">Total</th>
            <th className="text-right font-semibold">Daily Volume</th>
            <th className="text-right font-semibold">Owned</th>
          </tr>
        </thead>
        <tbody>
          {row.parts.map(p => (
            <tr key={p.slug} className="border-t border-border/30">
              <td className="py-0.5">
                <button type="button" title="Open the live warframe.market order book"
                  className="cursor-pointer border-0 bg-transparent p-0 text-left font-semibold hover:underline"
                  onClick={() => onInspect({ slug: p.slug, name: p.name })}>{p.name}</button>
              </td>
              <td className="text-right">×{p.qty}</td>
              <td className="text-right text-price-platinum">{plat(p.unit_price)}</td>
              <td className="text-right text-price-platinum">{plat(p.total_price)}</td>
              <td className="text-right">{decimal(p.daily_volume)}</td>
              <td className={`text-right ${p.owned >= p.qty ? "text-owned" : "text-muted"}`}>{p.owned}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="mt-1.5 flex flex-wrap items-center gap-2">
        <button className={BTN} onClick={() => onInspect({ slug: row.slug, name: row.name })}>Live Set Market</button>
        <span className="text-muted tabular-nums">
          Profit per trade {plat(row.profit_per_trade)}
          {" · "}Cost of missing parts {plat(row.missing_cost)}
          {" · "}Slowest seller: {row.bottleneck_part} ({decimal(row.bottleneck_daily_vol)}/day)
        </span>
      </div>
    </div>
  );
}

const Row = memo(function Row({ row, open, onToggle, onInspect }: {
  row: SetArbitrageRow; open: boolean; onToggle: (slug: string) => void; onInspect: Inspect;
}) {
  const [label, tone] = VERDICTS[row.verdict] ?? VERDICTS.fair;
  const [pace, paceTone] = LIQUIDITY[row.liquidity] ?? LIQUIDITY.low;
  return (
    <div role="rowgroup" className={`border-t border-border/40 ${LAZY}`}>
      <div role="row" className={`${COLUMNS} py-1 hover:bg-white/5`}>
        <span role="cell" className="flex flex-wrap items-center gap-1">
          <span className="font-semibold">{row.name}</span>
          {row.vaulted && <span className="orokin-badge text-vaulted">Vaulted</span>}
          {!row.exact_recipe && (
            <span className="orokin-badge text-warning" title="Assumes one of each part">Approximate</span>
          )}
          {row.owned_copies > 0 && (
            <span className="orokin-badge text-owned" title="Parts owned / parts needed">
              {row.owned_copies}/{row.total_part_copies}
            </span>
          )}
        </span>
        <span role="cell"><span className={`orokin-badge ${tone}`}>{label}</span></span>
        <span role="cell" className="text-right text-price-platinum">{plat(row.set_price)}</span>
        <span role="cell" className="text-right text-price-platinum">{plat(row.parts_sum)}</span>
        <span role="cell" className={`text-right font-bold ${tone}`} title="Set price − sum of parts">
          {signed(row.diff)}
          <span className="block text-10 font-normal text-muted">{decimal(row.margin_pct)}%</span>
        </span>
        <span role="cell">
          <span className={`orokin-badge ${paceTone}`} title={`Slowest seller: ${row.bottleneck_part}`}>
            {pace} · {decimal(row.bottleneck_daily_vol)}/day
          </span>
        </span>
        <span role="cell" className="text-right">
          <button className={BTN} aria-expanded={open} onClick={() => onToggle(row.slug)}>Details</button>
        </span>
      </div>
      {open && <Details row={row} onInspect={onInspect} />}
    </div>
  );
});

export function SetArbitrage({ report, onInspect }: { report: MarketIntelReport; onInspect: Inspect }) {
  const rows = report.set_arbitrage;
  const summary = useMemo(() => summarizeSetArbitrage(rows), [rows]);
  const [filter, setFilter] = useState<SetArbitrageFilter>(
    { query: "", verdict: "all", liquidity: "all", vaulted: "all", onlyOwned: false, sortBy: "absProfit" });
  const [limit, setLimit] = useState(PAGE);
  const [open, setOpen] = useState<string | null>(null);
  // A refresh may leave nothing owned, and the disabled box could not be unticked.
  const onlyOwned = filter.onlyOwned && summary.ownedSets > 0;

  const shown = useMemo(() => filterSetArbitrage(rows, { ...filter, onlyOwned }), [rows, filter, onlyOwned]);
  const approximate = useMemo(() => rows.some(r => !r.exact_recipe), [rows]);
  const toggle = useCallback((slug: string) => setOpen(current => (current === slug ? null : slug)), []);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<SetArbitrageFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };
  const { bestAssemble, bestPartOut, nearest } = summary;
  const best = (row: SetArbitrageRow | null) =>
    row ? `${signed(row.diff)} · liquidity: ${LIQUIDITY[row.liquidity][0]}` : "no opportunity";

  return (
    <Panel title="Set vs Parts" hint={`${counted(shown.length, "Prime Set")} · assemble or part out?`}>
      {approximate && (
        <p className="mb-2 text-11 text-warning">
          FrameForge recipe cache not found; sets that need several copies of a part are approximated with 1× each.
        </p>
      )}
      <div className="mb-2 grid grid-cols-2 gap-2 min-[980px]:grid-cols-4">
        <Kpi label="Best Set to Assemble" value={bestAssemble?.name ?? "—"} tone="text-void-teal"
          note={best(bestAssemble)} title="Largest gain from selling the parts as a set" />
        <Kpi label="Best Set to Part Out" value={bestPartOut?.name ?? "—"} tone="text-orokin-bright"
          note={best(bestPartOut)} title="Largest gain from selling the set part by part" />
        <Kpi label="Total Opportunities" value={formatCompact(summary.opportunities)} note={`out of ${counted(rows.length, "priced set")}`} />
        <Kpi label="Sets in Inventory" value={formatCompact(summary.ownedSets)}
          note={!nearest ? "no parts in inventory"
            : nearest.owned_copies >= nearest.total_part_copies ? `ready: ${nearest.name}`
              : `closest: ${nearest.name} (${nearest.owned_copies}/${nearest.total_part_copies}, ${formatPlat(nearest.missing_cost)} to finish)`} />
      </div>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select value={filter.verdict} onChange={verdict => change({ verdict })} label="Direction" options={[
          ["all", "All directions"], ["assemble", "Assemble & Sell"], ["partOut", "Part Out & Sell"], ["fair", "Balanced"],
        ]} />
        <Select value={filter.liquidity} onChange={liquidity => change({ liquidity })} label="Liquidity" options={[
          ["all", "Any liquidity"], ["high", "High"], ["mediumPlus", "Medium+"], ["low", "Low"],
        ]} />
        <Select value={filter.vaulted} onChange={vaulted => change({ vaulted })} label="Status"
          options={[["all", "All statuses"], ["vaulted", "Vaulted"], ["open", "Unvaulted"]]} />
        <label className="flex items-center gap-1 text-12">
          <input type="checkbox" checked={onlyOwned} disabled={summary.ownedSets === 0}
            onChange={e => change({ onlyOwned: e.target.checked })} />
          Only Sets I Own Parts Of
        </label>
        <Search value={filter.query} onChange={query => change({ query })} label="Search set or part…" />
        <Select<SetArbitrageSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sort" options={[
          ["absProfit", "Largest Difference"], ["assemble", "Assembly Profit"], ["partOut", "Part-Out Profit"],
          ["margin", "Margin %"], ["liquidity", "Liquidity"], ["setPrice", "Set Price"], ["completion", "Inventory Completion"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "No Prime Sets with a price; press Refresh to try again." : "No matching sets."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Set and part comparison" className="min-w-200 text-12 tabular-nums">
            <div role="row" className={`${COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Prime Set</span>
              <span role="columnheader">Verdict</span>
              <span role="columnheader" className="text-right">Set Price</span>
              <span role="columnheader" className="text-right">Sum of Parts</span>
              <span role="columnheader" className="text-right">Difference</span>
              <span role="columnheader" title="Daily sales of the slowest seller">Liquidity</span>
              <span role="columnheader"><span className="sr-only">Details</span></span>
            </div>
            {shown.slice(0, limit).map(row => (
              <Row key={row.slug} row={row} open={open === row.slug} onToggle={toggle} onInspect={onInspect} />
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
    </Panel>
  );
}
