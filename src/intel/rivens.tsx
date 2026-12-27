// Two templates of the market guide: the riven market, and what one's own rivens are worth.
import { Fragment, useMemo, useState } from "react";
import { Empty, Panel } from "../seller/cards";
import { BTN, NUM, TH } from "../seller/tableTools";
import { counted, formatPlat } from "./helpers";
import { LiveRivens } from "./liveRivens";
import { estimateManualRiven, filterRivens, RIVEN_TYPES, type RivenSort } from "./rivenHelpers";
import { LAZY, Search, Select } from "./templates";
import type { MarketIntelReport, OwnedRivenValuation, RivenMarketRow } from "./types";

const shortType = (itemType: string) => itemType.replace(" Riven Mod", "");
const rivenKey = (row: RivenMarketRow) => `${row.weapon_slug}|${row.item_type}`;

function LiveButton({ open, onClick }: { open: boolean; onClick: () => void }) {
  return (
    <button className={`${BTN} whitespace-nowrap ${open ? "border-void-teal/70 text-void-teal" : ""}`} aria-expanded={open} onClick={onClick}>
      Live WFM
    </button>
  );
}

// ─── 4. Riven market ──────────────────────────────────────────────────────────

const PAGE = 50;

export function RivenMarket({ report }: { report: MarketIntelReport }) {
  const [query, setQuery] = useState("");
  const [type, setType] = useState("");
  const [sort, setSort] = useState<RivenSort>("headline");
  const [limit, setLimit] = useState(PAGE);
  const [live, setLive] = useState<string | null>(null);
  const rows = useMemo(() => filterRivens(report.riven_market, query, type, sort), [report, query, type, sort]);
  /**
   * A new filter starts from the first page again. It also closes the live auctions: a row
   * that left the list and came back would send another request that nobody asked for.
   */
  const restart = <T,>(set: (v: T) => void) => (value: T) => { set(value); setLimit(PAGE); setLive(null); };

  return (
    <Panel title="Live Riven Market" hint={`${counted(rows.length, "weapon")} · DE weekly trade data`}>
      {report.veiled_rivens.length > 0 && (
        <div className="mb-2 flex flex-wrap items-center gap-1.5 text-11">
          <span className="orokin-eyebrow">Veiled riven floor</span>
          {report.veiled_rivens.map(v => (
            <span key={v.item_type} className="orokin-badge text-orokin" title={`${formatPlat(v.min)} – ${formatPlat(v.max)}`}>
              {shortType(v.item_type)} <b className="tabular-nums">{formatPlat(v.median)}</b>
            </span>
          ))}
        </div>
      )}
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Search value={query} onChange={restart(setQuery)} label="Search weapon…" />
        <Select value={type} onChange={restart(setType)} label="Riven type"
          options={[["", "All"], ...RIVEN_TYPES.map((t): [string, string] => [t, t])]} />
        <Select value={sort} onChange={restart(setSort)} label="Sort" options={[
          ["headline", "Headline Price"], ["popularity", "Popularity"], ["unrolled", "Unrolled"], ["rolled", "Rolled"], ["max", "Max"],
        ]} />
      </div>
      {rows.length === 0 ? <Empty>No matching weapons.</Empty> : (
        <table className="w-full text-12">
          <thead>
            <tr>
              <th className={TH}>Weapon</th>
              <th className={`${TH} ${NUM}`}>Unrolled</th>
              <th className={`${TH} ${NUM}`}>Rolled</th>
              <th className={`${TH} ${NUM}`}>Max</th>
              <th className={`${TH} ${NUM}`} title="DE's weekly popularity score">Popularity</th>
              <th className={TH}><span className="sr-only">Live listings</span></th>
            </tr>
          </thead>
          <tbody>
            {rows.slice(0, limit).map(row => {
              const key = rivenKey(row);
              return (
                <Fragment key={key}>
                  <tr className="border-t border-border/40 hover:bg-white/5">
                    <td className="px-2 py-1">
                      <span className="font-semibold">{row.weapon}</span>
                      <span className="ml-2 text-11 text-muted">{shortType(row.item_type)}</span>
                    </td>
                    <td className={`px-2 ${NUM} text-price-platinum`}>{formatPlat(row.unrolled_median)}</td>
                    <td className={`px-2 ${NUM} text-price-platinum`}>{formatPlat(row.rolled_median)}</td>
                    <td className={`px-2 ${NUM} text-muted`}>{formatPlat(row.max)}</td>
                    <td className={`px-2 ${NUM} text-muted`}>{Number(row.popularity.toFixed(1))}</td>
                    <td className="px-2 text-right">
                      <LiveButton open={live === key} onClick={() => setLive(live === key ? null : key)} />
                    </td>
                  </tr>
                  {live === key && (
                    <tr><td colSpan={6} className="px-2 pb-2"><LiveRivens key={row.weapon_slug} slug={row.weapon_slug} weapon={row.weapon} /></td></tr>
                  )}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      )}
      {rows.length > limit && (
        <div className="mt-2 flex justify-center gap-2">
          <button className={BTN} onClick={() => setLimit(limit + PAGE)}>Show more (+{PAGE})</button>
          <button className={BTN} onClick={() => setLimit(rows.length)}>All ({rows.length})</button>
        </div>
      )}
    </Panel>
  );
}

// ─── 5. My rivens and the calculator ──────────────────────────────────────────

function Band({ min, typical, high }: { min: number | null; typical: number | null; high: number | null }) {
  if (typical == null) return <span className="text-muted">No estimate</span>;
  return (
    <span className="tabular-nums">
      <span className="text-muted">{formatPlat(min)} – </span>
      <b className="text-14 text-price-platinum">{formatPlat(typical)}</b>
      <span className="text-muted"> – {formatPlat(high)}</span>
    </span>
  );
}

function Owned({ rivens }: { rivens: OwnedRivenValuation[] }) {
  const [live, setLive] = useState<string | null>(null);
  return (
    <Panel title="Rivens in My Inventory" hint="low – typical – high estimate">
      {rivens.length === 0 ? (
        <Empty>No rivens found in the FrameForge cache. The valuator below still works for any weapon.</Empty>
      ) : rivens.map((r, i) => {
        const id = `${r.item_id}:${i}`;
        const weapon = r.weapon;
        const slug = r.veiled ? null : r.weapon_slug;
        return (
          <article key={id} className={`border-t border-border/50 py-1.5 text-12 ${LAZY}`}>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span className="min-w-48 flex-1">
                <span className="font-semibold">{weapon ?? shortType(r.item_type)}</span>
                <span className="ml-2 text-riven-card">{r.veiled ? "Veiled riven" : r.mod_name}</span>
                {r.count > 1 && <span className="ml-1 text-muted">×{r.count}</span>}
                <span className="block text-11 text-muted">
                  {r.veiled ? shortType(r.item_type) : `${counted(r.rerolls, "roll")} · ${r.buffs.length} positive / ${r.curses.length} negative`}
                </span>
              </span>
              <Band min={r.est_min} typical={r.est_typical} high={r.est_high} />
              {slug && <LiveButton open={live === id} onClick={() => setLive(live === id ? null : id)} />}
            </div>
            <div className="text-11 text-muted">{r.basis}</div>
            {slug && live === id && <LiveRivens key={slug} slug={slug} weapon={weapon ?? slug} />}
          </article>
        );
      })}
    </Panel>
  );
}

function Calculator({ market }: { market: RivenMarketRow[] }) {
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState<string | null>(null);
  const [rolled, setRolled] = useState<"yes" | "no">("no");
  const [buffs, setBuffs] = useState<"2" | "3">("2");
  const [curses, setCurses] = useState<"0" | "1">("0");
  const [live, setLive] = useState(false);
  const matches = useMemo(() => (query.trim() ? filterRivens(market, query, "", "popularity").slice(0, 8) : []), [market, query]);
  const row = market.find(r => rivenKey(r) === chosen);
  const estimate = row && estimateManualRiven(row, rolled === "yes", Number(buffs), Number(curses));

  return (
    <Panel title="Instant Riven Valuator" hint="no FrameForge cache needed">
      <div className="flex flex-wrap items-center gap-2">
        <Search value={query} onChange={setQuery} label="Search and pick a weapon…" />
        <Select value={rolled} onChange={setRolled} label="Roll status" options={[["no", "Unrolled"], ["yes", "Rolled"]]} />
        <Select value={buffs} onChange={setBuffs} label="Number of positive stats" options={[["2", "2 positives"], ["3", "3 positives"]]} />
        <Select value={curses} onChange={setCurses} label="Number of negative stats" options={[["0", "No negative"], ["1", "1 negative"]]} />
      </div>
      {query.trim() && (
        <div className="mt-2 flex flex-wrap gap-1">
          {matches.length === 0 && <span className="text-11 text-muted">No matching weapons.</span>}
          {matches.map(r => (
            <button key={rivenKey(r)} className={BTN} onClick={() => { setChosen(rivenKey(r)); setQuery(""); setLive(false); }}>
              {r.weapon} <span className="text-11 text-muted">{shortType(r.item_type)}</span>
            </button>
          ))}
        </div>
      )}
      {row && estimate ? (
        <div className="mt-2 space-y-1 text-12">
          <div className="flex flex-wrap items-center gap-3">
            <span className="text-14 font-bold text-orokin-bright">{row.weapon}</span>
            <Band min={estimate.min} typical={estimate.typical} high={estimate.high} />
            <LiveButton open={live} onClick={() => setLive(!live)} />
          </div>
          <div className="text-11 text-muted">{estimate.note}</div>
          {live && <LiveRivens key={row.weapon_slug} slug={row.weapon_slug} weapon={row.weapon} />}
        </div>
      ) : (
        <p className="mt-2 text-12 text-muted">
          {market.length === 0 ? "Could not load the weekly riven data; press Refresh to try again." : "Pick a weapon to get an estimate."}
        </p>
      )}
    </Panel>
  );
}

export function MyRivens({ report }: { report: MarketIntelReport }) {
  return (
    <div className="space-y-2">
      <Owned rivens={report.my_rivens} />
      <Calculator market={report.riven_market} />
    </div>
  );
}
