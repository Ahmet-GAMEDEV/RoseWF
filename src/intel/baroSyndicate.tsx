// The ninth template of the market guide: what standing buys, and what ducats buy.
import { memo, useMemo, useState } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useWindowActive } from "../shared/useWindowActive";
import { counted, formatCompact, formatPlat } from "./helpers";
import {
  DUCAT_BANDS, filterBaroItems, filterDucanator, filterSyndicateOffers, formatCountdown, parseSyndicates,
  summarizeDucanator, summarizeSyndicateOffers, SYNDICATES,
  type DucanatorFilter, type DucanatorSort, type SyndicateFilter, type SyndicateSort,
} from "./syndicateHelpers";
import { LAZY, Search, Select } from "./templates";
import type {
  BaroItemRow, BaroReport, BaroVerdict, DucanatorRow, LiquidityTier, MarketIntelReport, SyndicateKind, SyndicateOfferRow,
} from "./types";

type Inspect = (item: InspectedItem) => void;
type Props = { report: MarketIntelReport; onInspect: Inspect };

const PAGE = 50;
const STORAGE_KEY = "ff_my_syndicates";

const ROW = "grid items-center gap-x-2 px-2";
const OFFER_COLUMNS = `${ROW} grid-cols-[minmax(12rem,1.8fr)_8rem_minmax(10rem,1.4fr)_repeat(3,minmax(5rem,1fr))_8rem]`;
const BARO_COLUMNS = `${ROW} grid-cols-[minmax(12rem,2fr)_repeat(6,minmax(4.5rem,1fr))_9rem]`;
const DUCAT_COLUMNS = `${ROW} grid-cols-[minmax(12rem,2fr)_repeat(5,minmax(5rem,1fr))]`;

const KINDS: Record<SyndicateKind, string> = {
  augment: "Warframe Augment",
  weaponAugment: "Weapon Augment",
  weapon: "Syndicate Weapon",
  archwingPart: "Archwing Part",
  special: "Special",
};

const LIQUIDITY: Record<LiquidityTier, [string, string]> = {
  high: ["High", "text-void-teal"],
  medium: ["Medium", "text-info"],
  low: ["Low", "text-warning"],
};

const VERDICTS: Record<BaroVerdict, [string, string, string]> = {
  buyProfit: ["Buy — Profit", "text-success", "Its median price is above the platinum value of its ducats"],
  buyFair: ["Break Even", "text-info", "Its median price is close to the platinum value of its ducats"],
  skip: ["Skip", "text-warning", "Not worth buying to resell"],
  untradable: ["Untradable", "text-muted", "For your own use only"],
};

const SYNDICATE_NAMES = new Map(SYNDICATES.map(s => [s.id, s.label]));
const syndicateNames = (row: SyndicateOfferRow) => row.syndicates.map(id => SYNDICATE_NAMES.get(id) ?? id).join(", ");

const decimal = (n: number) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const plat = (n: number | null) => (n == null ? "—" : `${decimal(n)}p`);

const OwnedBadge = ({ count }: { count: number }) =>
  count > 0 ? <span className="orokin-badge text-owned" title="Copies in your inventory">Owned ×{count}</span> : null;

function Check({ checked, disabled, onChange, children }: {
  checked: boolean; disabled?: boolean; onChange: (v: boolean) => void; children: string;
}) {
  return (
    <label className="flex items-center gap-1 text-12">
      <input type="checkbox" checked={checked} disabled={disabled} onChange={e => onChange(e.target.checked)} />
      {children}
    </label>
  );
}

function More({ total, limit, onLimit }: { total: number; limit: number; onLimit: (n: number) => void }) {
  if (total <= limit) return null;
  return (
    <div className="mt-2 flex justify-center gap-2">
      <button className={BTN} onClick={() => onLimit(limit + PAGE)}>Show more (+{PAGE})</button>
      <button className={BTN} onClick={() => onLimit(total)}>All ({total})</button>
    </div>
  );
}

// ─── 1. Syndicate standing ────────────────────────────────────────────────────

function loadSyndicates(): string[] {
  try { return parseSyndicates(localStorage.getItem(STORAGE_KEY)); } catch { return []; }
}

const OfferRow = memo(function OfferRow({ row, onInspect }: { row: SyndicateOfferRow; onInspect: Inspect }) {
  const [pace, tone] = LIQUIDITY[row.liquidity] ?? LIQUIDITY.low;
  // The figures are of the unranked mod; let the order book open there as well.
  const rank = row.kind === "augment" || row.kind === "weaponAugment" ? 0 : null;
  const inStock = row.syndicates.includes("kahl");
  return (
    <div role="row" className={`${OFFER_COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5 ${LAZY}`}>
      <span role="cell">
        <ItemName item={{ slug: row.slug, name: row.name, rank }} onInspect={onInspect} />
        {row.warframe && <span className="block text-10 text-muted">{row.warframe}</span>}
      </span>
      <span role="cell" className="text-11 text-muted">{KINDS[row.kind] ?? row.kind}</span>
      <span role="cell" className="text-11">{syndicateNames(row)}</span>
      <span role="cell" className="text-right font-bold text-price-platinum">{plat(row.median)}</span>
      <span role="cell" className="text-right">{row.standing_cost.toLocaleString("en-US")}{inStock && " Stock"}</span>
      <span role="cell" className={`text-right ${inStock ? "text-muted" : "font-semibold text-orokin"}`}
        title={inStock ? "Bought with Kahl's Stock, not with standing" : undefined}>
        {plat(inStock ? null : row.plat_per_25k)}
      </span>
      <span role="cell" className="text-right">
        <span className={`orokin-badge whitespace-nowrap ${tone}`}>{pace} · {decimal(row.daily_volume)}/day</span>
      </span>
    </div>
  );
});

function SyndicateOffers({ report, onInspect }: Props) {
  const rows = report.syndicate_offers;
  const [filter, setFilter] = useState<SyndicateFilter>(
    () => ({ query: "", syndicates: loadSyndicates(), kind: "all", liquidity: "all", sortBy: "price" }));
  const [limit, setLimit] = useState(PAGE);
  const mine = filter.syndicates;

  const shown = useMemo(() => filterSyndicateOffers(rows, filter), [rows, filter]);
  const { priciest, efficient, fastest } = useMemo(() => summarizeSyndicateOffers(rows, mine), [rows, mine]);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<SyndicateFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };
  const choose = (syndicates: string[]) => {
    change({ syndicates });
    // Without storage the choice lasts until the view is closed.
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(syndicates)); } catch { /* see above */ }
  };

  return (
    <Panel title="Syndicate Standing — Most Valuable" hint={`${counted(shown.length, "item")} · turn your standing into platinum`}>
      <div className="mb-2 flex flex-wrap items-center gap-1.5" role="group" aria-label="My Syndicates">
        <span className="orokin-eyebrow mr-1">My Syndicates</span>
        {SYNDICATES.map(s => {
          const on = mine.includes(s.id);
          return (
            <button key={s.id} aria-pressed={on} onClick={() => choose(on ? mine.filter(id => id !== s.id) : [...mine, s.id])}
              className={`cursor-pointer rounded-full border px-2.5 py-0.5 text-11 font-semibold transition-colors ${on
                ? "border-orokin/70 bg-orokin/18 text-orokin-bright"
                : `${s.group === "extra" ? "border-dashed" : ""} border-border text-muted hover:text-foreground`}`}>
              {s.label}
            </button>
          );
        })}
        {mine.length > 0
          ? <button className={BTN} onClick={() => choose([])}>Clear</button>
          : <span className="text-11 text-muted">None selected: showing all syndicates.</span>}
      </div>

      <div className="mb-2 grid grid-cols-1 gap-2 min-[980px]:grid-cols-3">
        <Kpi label="Most Expensive Syndicate Item" value={priciest?.name ?? "—"} tone="text-orokin-bright"
          note={priciest ? `${plat(priciest.median)} · ${syndicateNames(priciest)}` : "no items"}
          title="The item with the highest median price from the selected syndicates" />
        <Kpi label="Most Efficient (Plat / 25k Standing)" value={efficient?.name ?? "—"} tone="text-void-teal"
          note={efficient ? `${plat(efficient.plat_per_25k)} / 25k · liquidity: ${LIQUIDITY[efficient.liquidity]?.[0] ?? "—"}` : "no items bought with standing"}
          title="Most platinum per standing spent; items that sell regularly come first" />
        <Kpi label="Fastest Selling Item" value={fastest?.name ?? "—"} tone="text-info"
          note={fastest ? `${decimal(fastest.daily_volume)}/day · ${plat(fastest.median)}` : "no items"}
          title="The item with the most daily sales" />
      </div>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select<SyndicateFilter["kind"]> value={filter.kind} onChange={kind => change({ kind })} label="Type"
          options={[["all", "All types"], ...(Object.entries(KINDS) as [SyndicateKind, string][])]} />
        <Select value={filter.liquidity} onChange={liquidity => change({ liquidity })} label="Liquidity"
          options={[["all", "Any liquidity"], ["high", "High"], ["mediumPlus", "Medium+"]]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Search mod or Warframe…" />
        <Select<SyndicateSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sort" options={[
          ["price", "Most Expensive (Price)"], ["platPer25k", "Plat / 25k Standing"], ["score", "Profit × Volume"], ["volume", "Daily Volume"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "No syndicate items with a price; press Refresh to try again." : "No matching syndicate items."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Syndicate items" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${OFFER_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Item</span>
              <span role="columnheader">Type</span>
              <span role="columnheader">Syndicate</span>
              <span role="columnheader" className="text-right">Median</span>
              <span role="columnheader" className="text-right">Standing</span>
              <span role="columnheader" className="text-right" title="Platinum value of every 25,000 standing spent">Plat / 25k</span>
              <span role="columnheader" className="text-right" title="Average daily sales">Liquidity</span>
            </div>
            {shown.slice(0, limit).map(row => <OfferRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <More total={shown.length} limit={limit} onLimit={setLimit} />
    </Panel>
  );
}

// ─── 2. Baro Ki'Teer & ducanator ──────────────────────────────────────────────

const BaroRow = memo(function BaroRow({ row, onInspect }: { row: BaroItemRow; onInspect: Inspect }) {
  const [label, tone, reason] = VERDICTS[row.verdict] ?? VERDICTS.skip;
  const profit = row.net_profit;
  return (
    <div role="row" className={`${BARO_COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5 ${LAZY}`}>
      <span role="cell">
        {row.slug ? <ItemName item={{ slug: row.slug, name: row.name }} onInspect={onInspect} /> : <span className="font-semibold">{row.name}</span>}
      </span>
      <span role="cell" className="text-right font-semibold text-ducat">{row.ducats.toLocaleString("en-US")}</span>
      <span role="cell" className="text-right text-muted">{formatCompact(row.credits)}</span>
      <span role="cell" className="text-right text-price-platinum" title={`Daily sales: ${decimal(row.daily_volume)}`}>{plat(row.median_price)}</span>
      <span role="cell" className="text-right">{plat(row.plat_per_100_ducats)}</span>
      <span role="cell" title={row.implied_plat_cost == null ? undefined : `Platinum value of the ducats: ${plat(row.implied_plat_cost)}`}
        className={`text-right font-bold ${profit == null || profit === 0 ? "text-muted" : profit > 0 ? "text-success" : "text-danger"}`}>
        {profit != null && profit > 0 && "+"}{plat(profit)}
      </span>
      <span role="cell" className="text-right">{row.owned > 0 ? <OwnedBadge count={row.owned} /> : <span className="text-muted">—</span>}</span>
      <span role="cell"><span className={`orokin-badge whitespace-nowrap ${tone}`} title={reason}>{label}</span></span>
    </div>
  );
});

const localTime = (iso: string | null) =>
  iso && Number.isFinite(Date.parse(iso)) ? new Date(iso).toLocaleString("en-US", { dateStyle: "medium", timeStyle: "short" }) : undefined;

/** The report is a snapshot; the clock may since have passed Baro's arrival or departure. */
function BaroStatus({ baro, visible }: { baro: BaroReport; visible: boolean }) {
  const active = useWindowActive() && visible;
  const [now, setNow] = useState(Date.now);
  useActiveInterval(() => setNow(Date.now()), 30_000, active);
  const next = baro.active ? baro.expiry : baro.activation;
  const outdated = next != null && Date.parse(next) <= now;
  const place = baro.location || "unknown location";
  return (
    <div className={`rounded-6 border px-3 py-2 text-13 ${baro.active && !outdated ? "border-success/40 bg-success/10" : "border-border bg-white/3"}`}>
      <b>{outdated ? (baro.active ? "⏳ Baro Has Left" : "🟢 Baro Should Be Here") : baro.active ? "🟢 Baro Is Here" : "⏳ Baro Is on His Way"}</b>
      {" · "}{place}{" · "}
      {outdated ? "press Refresh for the current status" : (
        <span title={localTime(next)}>
          {baro.active ? "Leaves in" : "Arrives in"}: <b className="text-orokin-bright tabular-nums">{formatCountdown(next, now)}</b>
        </span>
      )}
    </div>
  );
}

function Baro({ baro, onInspect, visible }: { baro: BaroReport | null; onInspect: Inspect; visible: boolean }) {
  const [onlyTradable, setOnlyTradable] = useState(false);
  const [onlyMissing, setOnlyMissing] = useState(false);
  const shown = useMemo(() => filterBaroItems(baro?.items ?? [], onlyTradable, onlyMissing), [baro, onlyTradable, onlyMissing]);

  return (
    <Panel title="Baro Ki'Teer" hint={baro?.active ? `${counted(shown.length, "item")} · worth the ducats?` : undefined}>
      {!baro ? <Empty>Could not load Baro's status; press Refresh to try again.</Empty> : <BaroStatus baro={baro} visible={visible} />}
      {baro?.active && (
        <>
          <div className="my-2 flex flex-wrap items-center gap-3">
            <Check checked={onlyTradable} onChange={setOnlyTradable}>Tradable Only</Check>
            <Check checked={onlyMissing} onChange={setOnlyMissing}>Not Owned Only</Check>
            {baro.implied_ducats_per_plat != null && (
              <span className="ml-auto text-11 text-muted" title="Net profit is based on the ducat cost converted to platinum at this rate">
                Rate: 1p ≈ {decimal(baro.implied_ducats_per_plat)} ducats
              </span>
            )}
          </div>
          {shown.length === 0 ? (
            <Empty>{baro.items.length === 0 ? "Baro's inventory is not available yet; press Refresh to try again." : "No matching Baro items."}</Empty>
          ) : (
            <div className="overflow-x-auto">
              <div role="table" aria-label="Baro's inventory" className="min-w-220 text-12 tabular-nums">
                <div role="row" className={`${BARO_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
                  <span role="columnheader">Item</span>
                  <span role="columnheader" className="text-right">Ducats</span>
                  <span role="columnheader" className="text-right">Credits</span>
                  <span role="columnheader" className="text-right">Median</span>
                  <span role="columnheader" className="text-right" title="Platinum value of every 100 ducats spent">p/100d</span>
                  <span role="columnheader" className="text-right" title="Median − platinum value of the ducats">Net Profit</span>
                  <span role="columnheader" className="text-right">Owned</span>
                  <span role="columnheader">Verdict</span>
                </div>
                {shown.map(row => <BaroRow key={row.name} row={row} onInspect={onInspect} />)}
              </div>
            </div>
          )}
        </>
      )}
    </Panel>
  );
}

const DucatRow = memo(function DucatRow({ row, onInspect }: { row: DucanatorRow; onInspect: Inspect }) {
  return (
    <div role="row" className={`${DUCAT_COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5 ${LAZY}`}>
      <span role="cell" className="flex flex-wrap items-center gap-1">
        <ItemName item={{ slug: row.slug, name: row.name }} onInspect={onInspect} />
        <OwnedBadge count={row.owned} />
      </span>
      <span role="cell" className="text-right font-semibold text-ducat">{row.ducats}</span>
      <span role="cell" className="text-right text-price-platinum">{plat(row.median)}</span>
      <span role="cell" className="text-right font-bold text-orokin-bright">{decimal(row.ducats_per_plat)}</span>
      <span role="cell" className="text-right">{plat(row.plat_per_100_ducats)}</span>
      <span role="cell" className="text-right">{decimal(row.daily_volume)}</span>
    </div>
  );
});

function Ducanator({ rows, onInspect }: { rows: DucanatorRow[]; onInspect: Inspect }) {
  const [filter, setFilter] = useState<DucanatorFilter>({ query: "", ducats: null, onlyOwned: false, sortBy: "ducatsPerPlat" });
  const [limit, setLimit] = useState(PAGE);
  const { best, liquid, ownedRows } = useMemo(() => summarizeDucanator(rows), [rows]);
  // A refresh may leave nothing owned, and the disabled box could not be unticked.
  const onlyOwned = filter.onlyOwned && ownedRows > 0;
  const shown = useMemo(() => filterDucanator(rows, { ...filter, onlyOwned }), [rows, filter, onlyOwned]);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<DucanatorFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };

  return (
    <Panel title="Ducanator" hint={`${counted(shown.length, "Prime part")} · most ducats per platinum`}>
      <div className="mb-2 grid grid-cols-1 gap-2 min-[980px]:grid-cols-3">
        <Kpi label="Best Ducats / Plat" value={best ? `${decimal(best.ducats_per_plat)} ducats` : "—"} tone="text-ducat"
          note={best?.name ?? "no parts"} title="Ducats bought with 1 platinum; parts that sell regularly come first" />
        <Kpi label="Cost of 100 Ducats" value={plat(best?.plat_per_100_ducats ?? null)} tone="text-price-platinum"
          note={best ? `with a ${best.ducats}-ducat part at ${formatPlat(best.median)}` : "no parts"} title="Platinum needed to collect 100 ducats with the best part" />
        <Kpi label="Liquid Parts" value={formatCompact(liquid)} tone="text-void-teal" note={`out of ${counted(rows.length, "part")}`}
          title="Parts that sell at least 1.5 copies a day" />
      </div>
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select value={filter.ducats == null ? "" : String(filter.ducats)} label="Ducat band"
          onChange={band => change({ ducats: band ? Number(band) : null })}
          options={[["", "All ducat values"], ...DUCAT_BANDS.map((d): [string, string] => [String(d), `${d}d`])]} />
        <Check checked={onlyOwned} disabled={ownedRows === 0} onChange={value => change({ onlyOwned: value })}>Owned Only</Check>
        <Search value={filter.query} onChange={query => change({ query })} label="Search Prime part…" />
        <Select<DucanatorSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sort" options={[
          ["ducatsPerPlat", "Ducats / Plat"], ["volume", "Daily Volume"], ["price", "Price"], ["ducats", "Ducats"],
        ]} />
      </div>
      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "No ducat data; press Refresh to try again." : "No matching parts."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Ducanator" className="min-w-180 text-12 tabular-nums">
            <div role="row" className={`${DUCAT_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Prime Part</span>
              <span role="columnheader" className="text-right">Ducats</span>
              <span role="columnheader" className="text-right">Median</span>
              <span role="columnheader" className="text-right">Ducats / Plat</span>
              <span role="columnheader" className="text-right" title="Cost of collecting 100 ducats with this part">p/100d</span>
              <span role="columnheader" className="text-right">Daily Volume</span>
            </div>
            {shown.slice(0, limit).map(row => <DucatRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <More total={shown.length} limit={limit} onLimit={setLimit} />
    </Panel>
  );
}

// ─── The template ─────────────────────────────────────────────────────────────

type SubView = "syndicates" | "baro";
const SUB_VIEWS: [SubView, string][] = [
  ["syndicates", "⚔️ Syndicate Standing — Most Valuable"],
  ["baro", "🏛️ Baro Ki'Teer & Ducanator"],
];

export function BaroSyndicate({ report, onInspect, visible = true }: Props & { visible?: boolean }) {
  const [view, setView] = useState<SubView>("syndicates");
  return (
    <div className="space-y-2">
      <nav className="flex flex-wrap gap-1" aria-label="Syndicate and Baro views">
        {SUB_VIEWS.map(([id, label]) => (
          <button key={id} onClick={() => setView(id)} aria-current={view === id ? "page" : undefined}
            className={`${BTN} font-semibold ${view === id ? "border-void-teal/70 text-void-teal" : ""}`}>
            {label}
          </button>
        ))}
      </nav>
      {view === "syndicates" ? <SyndicateOffers report={report} onInspect={onInspect} /> : (
        <>
          <Baro baro={report.baro} onInspect={onInspect} visible={visible} />
          <Ducanator rows={report.ducanator} onInspect={onInspect} />
        </>
      )}
    </div>
  );
}
