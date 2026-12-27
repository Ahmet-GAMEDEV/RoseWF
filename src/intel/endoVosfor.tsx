// The tenth template of the market guide: what Endo and Vosfor are worth in platinum.
import { memo, useCallback, useMemo, useState, type ReactNode } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import type { InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import {
  calcPackEv, filterArcaneArbitrage, filterModFlips, PACK_VOSFOR, sellsPackItem, summarizeArcanes, summarizeModFlips,
  summarizeVosforRoi, type ArcaneFilter, type ArcaneSort, type ModFlipFilter, type ModFlipSort, type PackEv,
} from "./endoHelpers";
import { counted, formatChance, formatCompact, stillOffered } from "./helpers";
import { LAZY, Search, Segments, Select } from "./templates";
import type {
  ArcaneArbitrageRow, ArcanePackItem, ArcanePackRow, ArcaneVerdict, LiquidityTier, MarketIntelReport, ModFlipRow, ModRarity,
} from "./types";

type Inspect = (item: InspectedItem) => void;
type Props = { report: MarketIntelReport; onInspect: Inspect };
type Section = "mods" | "arcanes" | "packs";

const PAGE = 50;
const MOD_COLUMNS = "grid grid-cols-[minmax(11rem,1.8fr)_repeat(2,5.5rem)_repeat(4,minmax(5rem,1fr))_minmax(7.5rem,1fr)] items-center gap-x-2 px-2";
const ARCANE_COLUMNS = "grid grid-cols-[minmax(10rem,1.6fr)_7.5rem_repeat(2,6.5rem)_repeat(2,minmax(5rem,1fr))_minmax(6rem,1fr)_minmax(5rem,1fr)] items-center gap-x-2 px-2";
const PACK_COLUMNS = "grid grid-cols-[minmax(11rem,1.8fr)_repeat(6,minmax(5rem,1fr))_5.5rem] items-center gap-x-2 px-2";
const HEAD = "py-1.5 text-11 font-semibold text-muted";

const RARITIES: Record<ModRarity, [string, string]> = {
  Common: ["Common", "text-rarity-bronze"],
  Uncommon: ["Uncommon", "text-rarity-silver"],
  Rare: ["Rare", "text-rarity-gold"],
  Legendary: ["Legendary", "text-foreground"],
};

const LIQUIDITY: Record<LiquidityTier, [string, string]> = {
  high: ["High", "text-void-teal"],
  medium: ["Medium", "text-info"],
  low: ["Low", "text-warning"],
};

const VERDICTS: Record<ArcaneVerdict, [string, string]> = {
  mergeSell: ["Merge & Sell", "text-void-teal"],
  sellR0: ["Sell as R0", "text-orokin"],
  fair: ["Balanced", "text-muted"],
  partial: ["Missing Price", "text-inactive"],
};

const decimal = (n: number | null) => (n == null ? "—" : n.toLocaleString("en-US", { maximumFractionDigits: 1 }));
const fine = (n: number | null) => (n == null ? "—" : n.toLocaleString("en-US", { maximumFractionDigits: 2 }));
const plat = (n: number | null) => (n == null ? "—" : `${decimal(n)}p`);
const signed = (n: number | null) => (n == null ? "—" : `${n > 0 ? "+" : ""}${plat(n)}`);
const signedPct = (n: number) => `${n > 0 ? "+" : n < 0 ? "−" : ""}${decimal(Math.abs(n))}%`;
const gainTone = (n: number | null) => (n == null || n === 0 ? "text-muted" : n > 0 ? "text-success" : "text-danger");

/** The price of one rank; a click opens the live order book of exactly that rank. */
function RankPrice({ slug, name, rank, price, onInspect }: {
  slug: string; name: string; rank: number; price: number | null; onInspect: Inspect;
}) {
  return (
    <button type="button" className={`${BTN} whitespace-nowrap`} title={`Open the live order book of ${name} · R${rank}`}
      aria-label={`${name} R${rank} ${plat(price)}, open the live order book`} onClick={() => onInspect({ slug, name, rank })}>
      <span className="text-10 text-muted">R{rank}</span> <b className="text-price-platinum">{plat(price)}</b>
    </button>
  );
}

function Pager({ total, limit, onChange }: { total: number; limit: number; onChange: (limit: number) => void }) {
  if (total <= limit) return null;
  return (
    <div className="mt-2 flex justify-center gap-2">
      <button className={BTN} onClick={() => onChange(limit + PAGE)}>Show more (+{PAGE})</button>
      <button className={BTN} onClick={() => onChange(total)}>All ({total})</button>
    </div>
  );
}

const Kpis = ({ children }: { children: ReactNode }) => (
  <div className="mb-2 grid grid-cols-1 gap-2 min-[760px]:grid-cols-3">{children}</div>
);

// ─── Mods ─────────────────────────────────────────────────────────────────────

const ModRow = memo(function ModRow({ row, onInspect }: { row: ModFlipRow; onInspect: Inspect }) {
  const [rarity, rarityTone] = RARITIES[row.rarity] ?? RARITIES.Common;
  const [pace, paceTone] = LIQUIDITY[row.liquidity] ?? LIQUIDITY.low;
  return (
    <div role="row" className={`${MOD_COLUMNS} border-t border-border/40 py-1 hover:bg-white/5 ${LAZY}`}>
      <span role="cell" className="flex flex-wrap items-center gap-1">
        <span className="font-semibold">{row.name}</span>
        <span className={`orokin-badge ${rarityTone}`}>{rarity}</span>
        {row.high_credit_tax && (
          <span className="orokin-badge text-warning" title="1,000,000 credit trade tax">1M Credits</span>
        )}
      </span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={0} price={row.r0_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={row.max_rank} price={row.r10_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right">
        {decimal(row.endo_cost)}
        <span className="block text-10 text-muted" title="Credit cost of the upgrade">{formatCompact(row.credit_cost)} credits</span>
      </span>
      <span role="cell" className={`text-right font-bold ${gainTone(row.flip_profit)}`}>
        {signed(row.flip_profit)}
        <span className="block text-10 font-normal text-muted" title="Profit relative to the R0 purchase price">{signedPct(row.roi_pct)}</span>
      </span>
      <span role="cell" className="text-right font-bold text-orokin-bright">{fine(row.plat_per_1k_endo)}p</span>
      <span role="cell" className="text-right">
        {decimal(row.endo_per_plat)}
        <span className="block text-10 text-muted">{decimal(row.dissolve_endo)} Endo</span>
      </span>
      <span role="cell">
        <span className={`orokin-badge ${paceTone}`} title={`Volume in the period: R0 ${decimal(row.r0_volume)} · R${row.max_rank} ${decimal(row.r10_volume)}`}>
          {pace} · {decimal(row.r10_daily_vol)}/day
        </span>
      </span>
    </div>
  );
});

function ModEndo({ report, onInspect }: Props) {
  const rows = report.mod_flips;
  const [filter, setFilter] = useState<ModFlipFilter>(
    { query: "", hideHighTax: false, rarity: "all", liquidity: "all", sortBy: "platPer1kEndo" });
  const [limit, setLimit] = useState(PAGE);
  const shown = useMemo(() => filterModFlips(rows, filter), [rows, filter]);
  const { hideHighTax } = filter;
  // A mod the player has ruled out should not be the headline either.
  const { bestPlatPerEndo, bestFlip, bestEndoPerPlat } = useMemo(
    () => summarizeModFlips(hideHighTax ? rows.filter(r => !r.high_credit_tax) : rows), [rows, hideHighTax]);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<ModFlipFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };

  return (
    <Panel title="Mod Endo ROI (R0→Max)" hint={`${counted(shown.length, "mod")} · buy R0, upgrade with Endo, sell at max rank`}>
      <Kpis>
        <Kpi label="Best Plat / 1k Endo" value={bestPlatPerEndo?.name ?? "—"} tone="text-orokin-bright"
          note={bestPlatPerEndo ? `${fine(bestPlatPerEndo.plat_per_1k_endo)}p / 1,000 Endo · ${decimal(bestPlatPerEndo.r10_daily_vol)}/day` : "no profitable mods"}
          title="The mod that returns the most platinum per 1,000 Endo spent" />
        <Kpi label="Highest Flip Profit" value={bestFlip?.name ?? "—"} tone="text-success"
          note={bestFlip ? `${signed(bestFlip.flip_profit)} · ${decimal(bestFlip.endo_cost)} Endo` : "no profitable mods"}
          title="Largest gap between the max rank selling price and the R0 purchase price" />
        <Kpi label="Best Endo / Plat" value={bestEndoPerPlat?.name ?? "—"} tone="text-void-teal"
          note={bestEndoPerPlat ? `${decimal(bestEndoPerPlat.endo_per_plat)} Endo per 1p` : "no data"}
          title="The mod that gives the most Endo per platinum when a max rank copy is bought to dissolve" />
      </Kpis>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <label className="flex cursor-pointer items-center gap-1 text-12">
          <input type="checkbox" checked={hideHighTax} onChange={e => change({ hideHighTax: e.target.checked })} />
          Hide 1M Credit Tax (Primed/Archon)
        </label>
        <Select value={filter.rarity} onChange={rarity => change({ rarity })} label="Rarity" options={[
          ["all", "All rarities"], ["Common", RARITIES.Common[0]], ["Uncommon", RARITIES.Uncommon[0]],
          ["Rare", RARITIES.Rare[0]], ["Legendary", RARITIES.Legendary[0]],
        ]} />
        <Select value={filter.liquidity} onChange={liquidity => change({ liquidity })} label="Liquidity" options={[
          ["all", "Any liquidity"], ["high", "High"], ["mediumPlus", "Medium+"], ["low", "Low"],
        ]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Search mod…" />
        <Select<ModFlipSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sort" options={[
          ["platPer1kEndo", "Plat / 1k Endo"], ["flipProfit", "Flip Profit"], ["valueScore", "Value Score"],
          ["endoPerPlat", "Endo / Plat"], ["volume", "Max Rank Daily Volume"], ["r10Price", "Max Rank Price"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "No mods with both an R0 and a max rank price; press Refresh to try again." : "No matching mods."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Mod Endo returns" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${MOD_COLUMNS} ${HEAD}`}>
              <span role="columnheader">Mod</span>
              <span role="columnheader" className="text-right">R0 Buy</span>
              <span role="columnheader" className="text-right">Max Sell</span>
              <span role="columnheader" className="text-right" title="Endo and credits needed to upgrade from R0 to max rank">Endo Cost</span>
              <span role="columnheader" className="text-right">Flip Profit</span>
              <span role="columnheader" className="text-right">Plat / 1k Endo</span>
              <span role="columnheader" className="text-right" title="Endo per platinum when a max rank copy is bought to dissolve, and the Endo it yields">Endo / Plat</span>
              <span role="columnheader" title="Daily sales at max rank">Liquidity</span>
            </div>
            {shown.slice(0, limit).map(row => <ModRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <Pager total={shown.length} limit={limit} onChange={setLimit} />
      <p className="mt-2 text-10 text-muted">Credits spent on upgrading and trading are not included in the profit.</p>
    </Panel>
  );
}

// ─── Arcanes ──────────────────────────────────────────────────────────────────

const ArcaneRow = memo(function ArcaneRow({ row, onInspect }: { row: ArcaneArbitrageRow; onInspect: Inspect }) {
  const [label, tone] = VERDICTS[row.verdict] ?? VERDICTS.partial;
  return (
    <div role="row" className={`${ARCANE_COLUMNS} border-t border-border/40 py-1 hover:bg-white/5 ${LAZY}`}>
      <span role="cell">
        <span className="font-semibold">{row.name}</span>
        <span className="block text-10 text-muted">{row.copies_to_max} copies for R{row.max_rank}</span>
      </span>
      <span role="cell"><span className={`orokin-badge whitespace-nowrap ${tone}`}>{label}</span></span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={0} price={row.r0_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={row.max_rank} price={row.max_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right">
        {plat(row.r0_total_cost)}
        <span className="block text-10 text-muted" title="Max rank price divided by the copies it takes">Max per copy {plat(row.max_unit_equiv)}</span>
      </span>
      <span role="cell" className={`text-right font-bold ${tone}`} title="Max rank price − total of the R0 copies">
        {signed(row.diff)}
        {row.margin_pct != null && <span className="block text-10 font-normal text-muted">{decimal(Math.abs(row.margin_pct))}%</span>}
      </span>
      <span role="cell" className="text-right">
        <b className="text-void-teal">{decimal(row.vosfor_per_plat)}</b>
        <span className="block text-10 text-muted" title="Vosfor from dissolving: R0 · Max rank">{decimal(row.base_vosfor)} · {decimal(row.max_vosfor)}</span>
      </span>
      <span role="cell" className="text-right text-11" title="Average daily sales: R0 · Max rank">
        {decimal(row.r0_daily_vol)} · {decimal(row.max_daily_vol)}
      </span>
    </div>
  );
});

function Arcanes({ report, onInspect }: Props) {
  const rows = report.arcane_arbitrage;
  const [filter, setFilter] = useState<ArcaneFilter>({ query: "", verdict: "all", maxRank: "all", sortBy: "vosforPerPlat" });
  const [limit, setLimit] = useState(PAGE);
  const ranks = useMemo(() => [...new Set(rows.map(r => r.max_rank))].sort((a, b) => b - a), [rows]);
  const maxRank = filter.maxRank === "all" ? "all" : stillOffered(filter.maxRank, ranks, "all" as const);
  const shown = useMemo(() => filterArcaneArbitrage(rows, { ...filter, maxRank }), [rows, filter, maxRank]);
  const { bestMerge, bestSellR0, cheapestVosfor } = useMemo(() => summarizeArcanes(rows), [rows]);
  const change = (part: Partial<ArcaneFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };

  return (
    <Panel title="Arcane R0↔Max & Vosfor/Plat" hint={`${counted(shown.length, "arcane")} · merge, sell singly or dissolve`}>
      <Kpis>
        <Kpi label="Most Profitable Merge" value={bestMerge?.name ?? "—"} tone="text-void-teal"
          note={bestMerge ? `${signed(bestMerge.diff)} · ${bestMerge.copies_to_max}× R0 · Max ${decimal(bestMerge.max_daily_vol)}/day` : "no opportunity"}
          title="Largest profit from collecting R0 copies and selling at max rank" />
        <Kpi label="Largest R0 > Max Gap" value={bestSellR0?.name ?? "—"} tone="text-orokin-bright"
          note={bestSellR0 ? `R0 sells for ${plat(Math.abs(bestSellR0.diff ?? 0))} more · R0 ${decimal(bestSellR0.r0_daily_vol)}/day` : "no opportunity"}
          title="Largest advantage of selling the copies singly instead of merging them" />
        <Kpi label="Cheapest Vosfor / Plat" value={cheapestVosfor?.name ?? "—"} tone="text-success"
          note={cheapestVosfor ? `${decimal(cheapestVosfor.vosfor_per_plat)} Vosfor per 1p · R0 ${decimal(cheapestVosfor.r0_daily_vol)}/day` : "no data"}
          title="The arcane that gives the most Vosfor per platinum when bought to dissolve" />
      </Kpis>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select value={filter.verdict} onChange={verdict => change({ verdict })} label="Verdict" options={[
          ["all", "All verdicts"], ["mergeSell", VERDICTS.mergeSell[0]], ["sellR0", VERDICTS.sellR0[0]],
          ["fair", VERDICTS.fair[0]], ["partial", VERDICTS.partial[0]],
        ]} />
        <Select value={String(maxRank)} label="Max rank"
          onChange={rank => change({ maxRank: rank === "all" ? "all" : Number(rank) })}
          options={[["all", "All ranks"], ...ranks.map((r): [string, string] => [String(r), `Max R${r}`])]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Search arcane…" />
        <Select<ArcaneSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sort" options={[
          ["vosforPerPlat", "Vosfor / Plat"], ["mergeProfit", "Merge Profit"], ["r0Advantage", "R0 Sale Advantage"],
          ["maxPrice", "Max Rank Price"], ["maxVolume", "Max Rank Volume"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "No arcanes with a price; press Refresh to try again." : "No matching arcanes."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Arcane R0 and max rank comparison" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${ARCANE_COLUMNS} ${HEAD}`}>
              <span role="columnheader">Arcane</span>
              <span role="columnheader">Verdict</span>
              <span role="columnheader" className="text-right">R0</span>
              <span role="columnheader" className="text-right">Max Rank</span>
              <span role="columnheader" className="text-right" title="Total price of the R0 copies needed for max rank">R0 Total</span>
              <span role="columnheader" className="text-right">Difference</span>
              <span role="columnheader" className="text-right">Vosfor / Plat</span>
              <span role="columnheader" className="text-right" title="Average daily sales: R0 · Max rank">Volume/day</span>
            </div>
            {shown.slice(0, limit).map(row => <ArcaneRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <Pager total={shown.length} limit={limit} onChange={setLimit} />
    </Panel>
  );
}

// ─── Packs ────────────────────────────────────────────────────────────────────

function PackItems({ items, dissolvePlat, minDailyVol, onInspect }: {
  items: ArcanePackItem[]; dissolvePlat: number; minDailyVol: number; onInspect: Inspect;
}) {
  const sorted = useMemo(() => [...items].sort((a, b) => b.unit_price - a.unit_price || a.name.localeCompare(b.name, "en")), [items]);
  return (
    <div className="mx-2 mb-2 rounded-6 border border-border/60 bg-white/3 p-2 text-11">
      {sorted.map(item => {
        const sells = sellsPackItem(item, dissolvePlat, minDailyVol);
        return (
          <div key={item.slug} className={`flex flex-wrap items-center gap-x-3 border-t border-border/30 py-1 first:border-t-0 ${LAZY}`}>
            <span className="min-w-40 flex-1 font-semibold">
              {item.name} <span className="font-normal text-muted">{item.tier}</span>
            </span>
            <span className="w-28 text-right text-muted" title="Drop chance per draw">chance {formatChance(item.drop_chance_pct)}</span>
            <span className="w-24 text-right text-muted">{decimal(item.daily_volume)}/day</span>
            <RankPrice slug={item.slug} name={item.name} rank={0} price={item.unit_price} onInspect={onInspect} />
            <span className="w-36 text-right">
              <span className={`orokin-badge whitespace-nowrap ${sells ? "text-success" : "text-warning"}`}
                title={sells ? "Its price and volume are above the thresholds"
                  : item.unit_price <= 0 ? "No sales data" : item.unit_price < dissolvePlat ? "Its price is below the dissolve threshold" : "Its daily volume is below the threshold"}>
                {sells ? "Sell" : `Dissolve → ${decimal(item.base_vosfor)} Vosfor`}
              </span>
            </span>
          </div>
        );
      })}
    </div>
  );
}

const PackRow = memo(function PackRow({ pack, ev, open, dissolvePlat, minDailyVol, onToggle, onInspect }: {
  pack: ArcanePackRow; ev: PackEv; open: boolean; dissolvePlat: number; minDailyVol: number;
  onToggle: (key: string) => void; onInspect: Inspect;
}) {
  return (
    <div role="rowgroup" className={`border-t border-border/40 ${LAZY}`}>
      <div role="row" className={`${PACK_COLUMNS} py-1.5 hover:bg-white/5`}>
        <span role="cell">
          <span className="font-semibold">{pack.name}</span>
          <span className="block text-10 text-muted">{counted(pack.arcane_count, "arcane")} · {pack.priced_count} priced</span>
        </span>
        <span role="cell" className="text-right">{formatChance(pack.legendary_chance_pct)}</span>
        <span role="cell" className="text-right">{ev.keptCount}/{pack.items.length}</span>
        <span role="cell" className="text-right text-price-platinum">{plat(ev.directEv)}</span>
        <span role="cell" className="text-right">{decimal(ev.recycleFraction * 100)}%</span>
        <span role="cell" className="text-right font-bold text-orokin-bright">{plat(ev.totalEv)}</span>
        <span role="cell" className="text-right font-bold text-price-platinum">{plat(ev.platPer1kVosfor)}</span>
        <span role="cell" className="text-right">
          <button className={BTN} aria-expanded={open} aria-label={`${pack.name} arcane list`} onClick={() => onToggle(pack.key)}>Contents</button>
        </span>
      </div>
      {open && <PackItems items={pack.items} dissolvePlat={dissolvePlat} minDailyVol={minDailyVol} onInspect={onInspect} />}
    </div>
  );
});

function Slider({ label, title, value, max, unit, onChange }: {
  label: string; title: string; value: number; max: number; unit: string; onChange: (v: number) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-12" title={title}>
      {label}
      <input type="range" min={0} max={max} step={1} value={value} aria-valuetext={`${value}${unit}`}
        onChange={e => onChange(Number(e.target.value))} className="w-36 cursor-pointer accent-(--color-orokin)" />
      <b className="w-14 text-orokin-bright tabular-nums">{value}{unit}</b>
    </label>
  );
}

function Packs({ report, onInspect }: Props) {
  const { arcane_packs: packs, arcane_arbitrage: arcanes } = report;
  const [dissolvePlat, setDissolvePlat] = useState(10);
  const [minDailyVol, setMinDailyVol] = useState(1);
  const [open, setOpen] = useState<string | null>(null);
  const toggle = useCallback((key: string) => setOpen(current => (current === key ? null : key)), []);

  const rows = useMemo(() => packs
    .map(pack => ({ pack, ev: calcPackEv(pack.items, dissolvePlat, minDailyVol) }))
    .sort((a, b) => b.ev.totalEv - a.ev.totalEv || a.pack.name.localeCompare(b.pack.name, "en")),
  [packs, dissolvePlat, minDailyVol]);
  const { bestPack, bestEv, cheapestVosfor, cost200, netPackRoiPct } = useMemo(
    () => summarizeVosforRoi(packs, arcanes, dissolvePlat, minDailyVol), [packs, arcanes, dissolvePlat, minDailyVol]);

  return (
    <Panel title="Loid 200 Vosfor Pack EV" hint={`${counted(packs.length, "collection")} · 3 arcanes per pack`}>
      <Kpis>
        <Kpi label="Most Profitable Collection" value={bestPack?.name ?? "—"} tone="text-orokin-bright"
          note={bestEv ? `${plat(bestEv.totalEv)} expected value per pack` : "no arcanes worth selling at these thresholds"}
          title="Highest expected value, including new packs bought with dissolved arcanes" />
        <Kpi label="Plat / 1k Vosfor" value={plat(bestEv?.platPer1kVosfor ?? null)} tone="text-price-platinum"
          note="in the most profitable collection, 1,000 Vosfor = 5 packs" />
        <Kpi label="Net Pack ROI" value={netPackRoiPct == null ? "—" : signedPct(netPackRoiPct)} tone={gainTone(netPackRoiPct)}
          note={cheapestVosfor && cost200 != null ? `${PACK_VOSFOR} Vosfor ≈ ${plat(cost200)} · dissolving ${cheapestVosfor.name}` : "no priced Vosfor source"}
          title="Net return of the most profitable pack if you get the Vosfor by dissolving the cheapest arcane" />
      </Kpis>

      <div className="mb-2 flex flex-wrap items-center gap-x-5 gap-y-2">
        <Slider label="Dissolve Threshold" title="Arcanes cheaper than this are dissolved, not sold" value={dissolvePlat} max={50} unit="p" onChange={setDissolvePlat} />
        <Slider label="Min Daily Volume" title="Arcanes that sell slower than this are dissolved" value={minDailyVol} max={10} unit="/day" onChange={setMinDailyVol} />
      </div>

      {rows.length === 0 ? <Empty>No collection data; press Refresh to try again.</Empty> : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Loid's arcane collections" className="min-w-200 text-12 tabular-nums">
            <div role="row" className={`${PACK_COLUMNS} ${HEAD}`}>
              <span role="columnheader">Collection</span>
              <span role="columnheader" className="text-right" title="Chance of a Legendary arcane per draw">Legendary Chance</span>
              <span role="columnheader" className="text-right" title="Number of arcanes to sell at these thresholds">To Sell</span>
              <span role="columnheader" className="text-right" title="Expected value of what is sold from a single pack">Direct EV</span>
              <span role="columnheader" className="text-right" title="Share of a new pack paid for by the dissolved arcanes">Recycling</span>
              <span role="columnheader" className="text-right" title="Direct EV ÷ (1 − recycling)">Total EV</span>
              <span role="columnheader" className="text-right">Plat / 1k Vosfor</span>
              <span role="columnheader"><span className="sr-only">Details</span></span>
            </div>
            {rows.map(({ pack, ev }) => (
              <PackRow key={pack.key} pack={pack} ev={ev} open={open === pack.key} dissolvePlat={dissolvePlat}
                minDailyVol={minDailyVol} onToggle={toggle} onInspect={onInspect} />
            ))}
          </div>
        </div>
      )}
      <p className="mt-2 text-10 text-muted">
        Expected value is an average over many packs; a single pack can turn out very differently. Prices are for R0.
        Collection contents and drop chances are approximate; compare them with the in-game list before buying.
      </p>
    </Panel>
  );
}

// ─── Template ─────────────────────────────────────────────────────────────────

export function EndoVosfor({ report, onInspect }: Props) {
  const [section, setSection] = useState<Section>("mods");
  return (
    <div className="space-y-2">
      <div className="flex">
        <Segments value={section} onChange={setSection} label="Section" options={[
          ["mods", "⚡ Mod Endo ROI (R0→Max)"],
          ["arcanes", "🔮 Arcane R0↔Max & Vosfor/Plat"],
          ["packs", "📦 Loid 200 Vosfor Pack EV"],
        ]} />
      </div>
      {section === "mods" && <ModEndo report={report} onInspect={onInspect} />}
      {section === "arcanes" && <Arcanes report={report} onInspect={onInspect} />}
      {section === "packs" && <Packs report={report} onInspect={onInspect} />}
    </div>
  );
}
