// The ninth template of the market guide: what Varzia's relics return per Aya,
// and what a Kuva Lich or Tenet Sister weapon goes for right now.
import { memo, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Empty, Kpi, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { BTN, CopyButton } from "../seller/tableTools";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useWindowActive } from "../shared/useWindowActive";
import { counted, formatCompact, formatPlat } from "./helpers";
import {
  ADVERSARY_ELEMENTS, elementLabel, filterVarziaRelics, formatDaysLeft, KUVA_WEAPONS, lichWhisper, summarizeVarzia,
  TENET_WEAPONS, varziaTime, type AdversaryElement, type AdversaryKind, type AdversarySearchResult, type VarziaFilter,
  type VarziaRelicRow, type VarziaReport, type VarziaSetRow, type VarziaSort, type VarziaTime,
} from "./resurgenceHelpers";
import { LAZY, Search, Select } from "./templates";

type Inspect = (item: InspectedItem) => void;
type SubView = "varzia" | "adversary";

const SUB_VIEWS: [SubView, string][] = [
  ["varzia", "👑 Varzia · Plat/Aya ROI"],
  ["adversary", "☠️ Lich & Sister Pricer"],
];

/** Averages and ratios: a decimal matters on cheap relics. */
const decimal = (n: number) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const ev = (n: number | null) => (n == null ? "—" : `${decimal(n)}p`);
const signedPct = (n: number) => `${n > 0 ? "+" : n < 0 ? "−" : ""}${decimal(Math.abs(n))}%`;

// ─── Varzia ───────────────────────────────────────────────────────────────────

const RELIC_COLUMNS = "grid grid-cols-[minmax(8rem,1.2fr)_4rem_repeat(4,minmax(5rem,1fr))_minmax(10rem,1.8fr)_4rem] items-center gap-x-2 px-2";

const inspectedRelic = (row: VarziaRelicRow): InspectedItem => ({ slug: row.slug, name: row.name, subtype: "intact" });

function FeaturedSets({ sets, endingSoon, onInspect }: { sets: VarziaSetRow[]; endingSoon: boolean; onInspect: Inspect }) {
  return (
    <section className="mb-3" aria-label="Featured Prime Sets">
      <h3 className="orokin-eyebrow mb-1">Featured Prime Sets</h3>
      <ul className="flex flex-wrap gap-2">
        {sets.map(set => (
          <li key={set.slug} className="rounded-6 border border-border/60 bg-white/3 px-2.5 py-1.5 text-12">
            <div className="flex flex-wrap items-center gap-1.5">
              <ItemName item={{ slug: set.slug, name: set.name }} onInspect={onInspect} />
              {endingSoon && <span className="orokin-badge text-orokin-bright" title="Returns to the Vault when the rotation ends">⏳ Ending soon</span>}
            </div>
            <div className="mt-0.5 text-11 text-muted tabular-nums">
              <b className="text-price-platinum">{formatPlat(set.median)}</b>
              {" · "}{decimal(set.daily_volume)} sales/day
              {set.change_30d_pct != null && (
                <span title="Price change over the last 30 days"
                  className={set.change_30d_pct > 0 ? "text-success" : set.change_30d_pct < 0 ? "text-danger" : ""}>
                  {" · "}30d {signedPct(set.change_30d_pct)}
                </span>
              )}
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

const RelicRow = memo(function RelicRow({ row, onInspect }: { row: VarziaRelicRow; onInspect: Inspect }) {
  return (
    <div role="row" className={`${RELIC_COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5 ${LAZY}`}>
      <span role="cell"><ItemName item={inspectedRelic(row)} onInspect={onInspect} /></span>
      <span role="cell" className="text-right">{row.aya_cost}</span>
      <span role="cell" className="text-right" title={`Solo Intact ${ev(row.solo_intact_ev)}`}>{ev(row.radshare_ev)}</span>
      <span role="cell" className="text-right font-bold text-void-teal">{ev(row.plat_per_aya_radshare)}</span>
      <span role="cell" className="text-right text-price-platinum">{formatPlat(row.sealed_intact_price)}</span>
      <span role="cell" className="text-right font-bold text-orokin">{ev(row.plat_per_aya_sealed)}</span>
      <span role="cell">
        {row.top_reward ? (
          <>
            <ItemName item={{ slug: row.top_reward_slug ?? "", name: row.top_reward }}
              onInspect={row.top_reward_slug ? onInspect : undefined} />
            <span className="text-muted"> · {formatPlat(row.top_reward_price)}</span>
          </>
        ) : "—"}
      </span>
      <span role="cell" className="text-right">
        {row.owned_total > 0 ? <span className="orokin-badge text-owned">×{row.owned_total}</span> : <span className="text-muted">—</span>}
      </span>
    </div>
  );
});

function VarziaView({ varzia, time, onInspect }: { varzia: VarziaReport; time: VarziaTime; onInspect: Inspect }) {
  const rows = varzia.relics;
  const [filter, setFilter] = useState<VarziaFilter>({ query: "", sortBy: "radshareAya" });
  const shown = useMemo(() => filterVarziaRelics(rows, filter), [rows, filter]);
  const { bestRadshare, bestSealed, totalOwned } = useMemo(() => summarizeVarzia(rows), [rows]);

  return (
    <Panel title="Prime Resurgence · Varzia" hint={`${counted(shown.length, "relic")} · time left ${formatDaysLeft(time.daysLeft)}`}>
      {time.endingSoon && (
        <p role="status" className="mb-2 rounded-6 border border-orokin/50 bg-orokin/12 px-3 py-1.5 text-12 font-semibold text-orokin-bright">
          ⏳ Prime Resurgence is ending soon — stock up before these sets return to the Vault!
        </p>
      )}
      <div className="mb-3 grid grid-cols-1 gap-2 min-[980px]:grid-cols-3">
        <Kpi label="Best Plat / Aya (Radshare)" value={bestRadshare ? ev(bestRadshare.plat_per_aya_radshare) : "—"} tone="text-void-teal"
          note={bestRadshare?.name ?? "no price data"} title="Expected platinum per Aya if the relic is refined to Radiant and opened in a squad of four" />
        <Kpi label="Best Plat / Aya (Sealed)" value={bestSealed ? ev(bestSealed.plat_per_aya_sealed) : "—"} tone="text-orokin-bright"
          note={bestSealed?.name ?? "no price data"} title="Platinum per Aya if the relic is sold unopened" />
        <Kpi label="Total Varzia Relics" value={formatCompact(rows.length)} tone="text-owned" note={`×${totalOwned} owned in total`} />
      </div>

      {varzia.featured_sets.length > 0 && <FeaturedSets sets={varzia.featured_sets} endingSoon={time.endingSoon} onInspect={onInspect} />}

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Search value={filter.query} onChange={query => setFilter({ ...filter, query })} label="Search relic or reward…" />
        <Select<VarziaSort> value={filter.sortBy} onChange={sortBy => setFilter({ ...filter, sortBy })} label="Sort" options={[
          ["radshareAya", "Plat/Aya (Radshare)"], ["sealedAya", "Plat/Aya (Sealed)"], ["radshareEv", "Radshare EV"],
          ["topReward", "Top Reward"], ["owned", "Owned Count"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "Could not load Varzia's relic list; press Refresh to try again." : "No matching relics."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Varzia's relics" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${RELIC_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Relic</span>
              <span role="columnheader" className="text-right">Aya</span>
              <span role="columnheader" className="text-right" title="Expected best reward in a Radiant squad of four">Radshare EV</span>
              <span role="columnheader" className="text-right">Plat/Aya Radshare</span>
              <span role="columnheader" className="text-right">Sealed Price</span>
              <span role="columnheader" className="text-right">Plat/Aya Sealed</span>
              <span role="columnheader">Top Reward</span>
              <span role="columnheader" className="text-right">Owned</span>
            </div>
            {shown.map(row => <RelicRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
    </Panel>
  );
}

// ─── Lich and Sister ──────────────────────────────────────────────────────────

const AUCTION_COLUMNS = "grid grid-cols-[minmax(10rem,1.4fr)_minmax(9rem,1.3fr)_6rem_5rem_minmax(7rem,1fr)_5rem_7.5rem] items-center gap-x-2 px-2";
const MAX_ROWS = 25;
/** The bonus every such weapon has at least, and the most it can have. */
const MIN_DAMAGE = 25;
const MAX_DAMAGE = 60;

const KIND_NAMES: Record<AdversaryKind, string> = { lich: "Kuva Lich", sister: "Tenet Sister" };

const STATUS: Record<string, [string, string]> = {
  ingame: ["In Game", "text-success"],
  online: ["Online", "text-info"],
};
const OFFLINE: [string, string] = ["Offline", "text-inactive"];

type AdversaryQuery = {
  kind: AdversaryKind;
  weapon: string;
  element: "" | AdversaryElement;
  ephemera: "any" | "yes" | "no";
  minDamage: number;
};

const weaponsOf = (kind: AdversaryKind) => (kind === "lich" ? KUVA_WEAPONS : TENET_WEAPONS);

/** What the shown result was searched for; the form may have changed since. */
function describe({ kind, weapon, element, ephemera, minDamage }: AdversaryQuery): string {
  return [
    KIND_NAMES[kind],
    weaponsOf(kind).find(w => w.slug === weapon)?.name ?? "all weapons",
    element ? elementLabel(element) : "all elements",
    ephemera !== "any" && (ephemera === "yes" ? "with ephemera" : "without ephemera"),
    `at least ${minDamage}%`,
  ].filter(Boolean).join(" · ");
}

function Auctions({ result }: { result: AdversarySearchResult }) {
  const rows = result.auctions.slice(0, MAX_ROWS);
  if (rows.length === 0) return <Empty>No open listings match these criteria.</Empty>;
  return (
    <>
      <div className="mb-2 grid grid-cols-1 gap-2 min-[980px]:grid-cols-3">
        <Kpi label="Floor Price" value={formatPlat(result.min_price)} tone="text-success" note="cheapest listing" />
        <Kpi label="Median Price" value={formatPlat(result.median_price)} tone="text-price-platinum" note="middle of the listings" />
        <Kpi label="75th Percentile / Listings" value={formatPlat(result.p75_price)} tone="text-orokin-bright"
          note={`${counted(result.total_found, "listing")} found`} title="Three quarters of the listings are at or below this price" />
      </div>
      <div className="overflow-x-auto">
        <div role="table" aria-label="Live auctions" className="min-w-200 text-12 tabular-nums">
          <div role="row" className={`${AUCTION_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
            <span role="columnheader">Seller</span>
            <span role="columnheader">Weapon</span>
            <span role="columnheader">Element</span>
            <span role="columnheader" className="text-right">Damage</span>
            <span role="columnheader">Ephemera</span>
            <span role="columnheader" className="text-right">Price</span>
            <span role="columnheader"><span className="sr-only">Message</span></span>
          </div>
          {rows.map(a => {
            const [status, tone] = STATUS[a.status] ?? OFFLINE;
            const whisper = lichWhisper(a);
            return (
              <div key={a.id} role="row" className={`${AUCTION_COLUMNS} border-t border-border/40 py-1 hover:bg-white/5`}>
                <span role="cell" className="flex min-w-0 items-center gap-1.5">
                  <span className="truncate" title={a.seller}>{a.seller}</span>
                  <span className={`orokin-badge shrink-0 ${tone}`}>{status}</span>
                </span>
                <span role="cell" className="font-semibold">{a.weapon_name}</span>
                <span role="cell">{elementLabel(a.element)}</span>
                <span role="cell" className="text-right font-bold">{decimal(a.damage)}%</span>
                <span role="cell">
                  {a.has_ephemera
                    ? <span className="orokin-badge text-kuva">✦ {a.ephemera ?? "Ephemera"}</span>
                    : <span className="text-muted">—</span>}
                </span>
                <span role="cell" className="text-right font-bold text-price-platinum" title={`Starting price ${formatPlat(a.starting_price)}`}>
                  {formatPlat(a.buyout_price)}
                </span>
                <span role="cell" className="text-right"><CopyButton text={whisper} label="Copy /w" disabled={!whisper} /></span>
              </div>
            );
          })}
        </div>
      </div>
    </>
  );
}

/** Asks warframe.market only when the button is pressed. */
function AdversaryView() {
  const [query, setQuery] = useState<AdversaryQuery>(
    { kind: "lich", weapon: "", element: "", ephemera: "any", minDamage: MIN_DAMAGE });
  const [found, setFound] = useState<{ query: AdversaryQuery; result: AdversarySearchResult } | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const change = (part: Partial<AdversaryQuery>) => setQuery({ ...query, ...part });

  // The button is disabled meanwhile, so there is never a second answer to race.
  const search = () => {
    setLoading(true);
    setError(null);
    invoke<AdversarySearchResult>("wfm_search_adversary_auctions", {
      kind: query.kind,
      weapon: query.weapon || null,
      element: query.element || null,
      hasEphemera: query.ephemera === "any" ? null : query.ephemera === "yes",
      minDamage: query.minDamage,
    })
      .then(result => setFound({ query, result }))
      .catch(e => { setFound(null); setError(String(e)); })
      .finally(() => setLoading(false));
  };

  return (
    <Panel title="Lich & Sister Pricer" hint="live warframe.market listings">
      <form className="mb-2 flex flex-wrap items-center gap-2" onSubmit={e => { e.preventDefault(); if (!loading) search(); }}>
        {/* The weapon belongs to the kind. */}
        <Select<AdversaryKind> value={query.kind} onChange={kind => change({ kind, weapon: "" })} label="Type"
          options={[["lich", KIND_NAMES.lich], ["sister", KIND_NAMES.sister]]} />
        <Select value={query.weapon} onChange={weapon => change({ weapon })} label="Weapon"
          options={[["", "Weapon: All"], ...weaponsOf(query.kind).map((w): [string, string] => [w.slug, w.name])]} />
        <Select<AdversaryQuery["element"]> value={query.element} onChange={element => change({ element })} label="Element"
          options={[["", "Element: All"], ...ADVERSARY_ELEMENTS.map((e): [AdversaryElement, string] => [e.id, e.label])]} />
        <Select<AdversaryQuery["ephemera"]> value={query.ephemera} onChange={ephemera => change({ ephemera })} label="Ephemera"
          options={[["any", "Ephemera: Any"], ["yes", "Ephemera: Yes"], ["no", "Ephemera: No"]]} />
        <label className="flex items-center gap-1.5 text-12">
          Min Damage
          <input type="range" min={MIN_DAMAGE} max={MAX_DAMAGE} value={query.minDamage}
            onChange={e => change({ minDamage: Number(e.target.value) })} className="w-28 cursor-pointer accent-(--color-orokin)" />
          <b className="w-8 tabular-nums">{query.minDamage}%</b>
        </label>
        <button type="submit" disabled={loading} className={`${BTN} font-semibold`}>{loading ? "Searching…" : "Search Live WFM"}</button>
      </form>

      {error && <div role="alert" className="mb-2 rounded-6 border border-danger/40 bg-danger/10 px-3 py-1.5 text-12 text-danger">{error}</div>}
      {loading ? (
        <Empty>Loading listings… Repeated searches may wait up to a minute because of the rate limit.</Empty>
      ) : found ? (
        <>
          <p className="mb-2 text-11 text-muted">Results: {describe(found.query)}</p>
          <Auctions result={found.result} />
        </>
      ) : !error && (
        <Empty>Choose your criteria and press "Search Live WFM"; no request is sent until then.</Empty>
      )}
    </Panel>
  );
}

// ─── Template ─────────────────────────────────────────────────────────────────

export function ResurgenceLich({ varzia, onInspect, visible = true }: {
  varzia: VarziaReport | null; onInspect: Inspect; visible?: boolean;
}) {
  const [view, setView] = useState<SubView>("varzia");
  const [now, setNow] = useState(Date.now);
  useActiveInterval(() => setNow(Date.now()), 60_000, useWindowActive() && visible);
  const time = varzia && varziaTime(varzia, now);
  return (
    <div className="space-y-2">
      <div role="group" aria-label="Subview" className="flex flex-wrap gap-1">
        {SUB_VIEWS.map(([id, label]) => (
          <button key={id} aria-pressed={view === id} onClick={() => setView(id)}
            className={`${BTN} ${view === id ? "border-orokin/70 bg-orokin/12 text-orokin-bright" : ""}`}>
            {label}
          </button>
        ))}
      </div>
      {view === "varzia" && (varzia && time?.active ? <VarziaView varzia={varzia} time={time} onInspect={onInspect} /> : (
        <Panel title="Prime Resurgence · Varzia">
          <Empty>
            {varzia?.active ? "The Prime Resurgence rotation has ended; press Refresh for the new one."
              : varzia ? "There is no active Prime Resurgence rotation right now. The Plat/Aya comparison will appear here when Varzia brings new relics."
              : "Prime Resurgence data is not available right now; press Refresh to try again."}
          </Empty>
        </Panel>
      ))}
      {/* Only hidden, so that a look at Varzia does not cost the search result. */}
      <div hidden={view !== "adversary"}><AdversaryView /></div>
    </div>
  );
}
