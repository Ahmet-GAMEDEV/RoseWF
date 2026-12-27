// The sixth template of the market guide: what a relic is worth opened or sealed.
import { memo, useCallback, useMemo, useState } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import type { InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import { counted, formatChance, formatCompact, formatPlat, stillOffered } from "./helpers";
import { filterRelicAdvisor, RELIC_TIERS, summarizeOwnedRelics, type RelicFilter, type RelicSort } from "./relicHelpers";
import { LAZY, Search, Select } from "./templates";
import type { MarketIntelReport, RelicAdvisorRow, RelicVerdict } from "./types";

type Inspect = (item: InspectedItem) => void;

const PAGE = 50;
const COLUMNS = "grid grid-cols-[minmax(8rem,1.3fr)_6.5rem_repeat(5,minmax(4.5rem,1fr))_minmax(9rem,1.6fr)_4.5rem] items-center gap-x-2 px-2";

const VERDICTS: Record<RelicVerdict, [string, string]> = {
  radshare: ["Radshare", "text-void-teal"],
  sellSealed: ["Sell Sealed", "text-orokin"],
  openIntact: ["Open Intact", "text-info"],
  ducatFodder: ["Ducat Fodder", "text-ducat"],
  noData: ["No Data", "text-muted"],
};

const RARITY: Record<string, string> = {
  Common: "text-rarity-bronze",
  Uncommon: "text-rarity-silver",
  Rare: "text-rarity-gold",
};

/** Expected values are averages: a decimal matters on cheap relics. */
const ev = (n: number) => `${(Math.abs(n) < 0.05 ? 0 : n).toLocaleString("en-US", { maximumFractionDigits: 1 })}p`;
const signed = (n: number) => (Math.abs(n) < 0.05 ? "0p" : `${n > 0 ? "+" : ""}${ev(n)}`);

function ownedTitle({ intact, exceptional, flawless, radiant }: RelicAdvisorRow["owned"]) {
  return `Intact ${intact} · Exceptional ${exceptional} · Flawless ${flawless} · Radiant ${radiant}`;
}

function Details({ row, onInspect }: { row: RelicAdvisorRow; onInspect: Inspect }) {
  const sealed = (subtype: "intact" | "radiant") => onInspect({ slug: row.slug, name: `${row.name} Relic`, subtype });
  return (
    <div className="mx-2 mb-2 rounded-6 border border-border/60 bg-white/3 p-2 text-11">
      <p className="mb-1 text-muted">{row.verdict_reason}</p>
      <table className="w-full tabular-nums">
        <thead className="text-muted">
          <tr>
            <th className="text-left font-semibold">Reward</th>
            <th className="text-right font-semibold">Intact → Radiant</th>
            <th className="text-right font-semibold">Price</th>
            <th className="text-right font-semibold">Ducats</th>
          </tr>
        </thead>
        <tbody>
          {row.rewards.map(r => (
            <tr key={r.name} className="border-t border-border/30">
              <td className={`py-0.5 ${RARITY[r.rarity] ?? ""}`} title={r.rarity}>
                {r.slug
                  ? <button type="button" title="Open the live warframe.market order book"
                      className="cursor-pointer border-0 bg-transparent p-0 text-left font-semibold hover:underline"
                      onClick={() => onInspect({ slug: r.slug!, name: r.name })}>{r.name}</button>
                  : r.name}
              </td>
              <td className="text-right">{formatChance(r.intact_chance)} → {formatChance(r.radiant_chance)}</td>
              <td className="text-right text-price-platinum">{r.price > 0 ? formatPlat(r.price) : "—"}</td>
              <td className="text-right text-ducat">{r.ducats || "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="mt-1.5 flex flex-wrap items-center gap-2">
        <button className={BTN} onClick={() => sealed("intact")}>Intact relic market</button>
        {row.sealed_radiant_price != null && <button className={BTN} onClick={() => sealed("radiant")}>Radiant relic market</button>}
        <span className="text-muted tabular-nums">
          Solo Radiant {ev(row.solo_radiant_ev)} ({signed(row.trace_gain_solo)}) · 4-Player Intact {ev(row.intshare_ev)}
          {" · "}Ducats: Intact {row.solo_intact_ducats.toFixed(0)}, Radiant {row.solo_radiant_ducats.toFixed(0)}
        </span>
        {row.best_node && (
          <span className="ml-auto text-void-teal">
            Best farm: {row.best_node.location} · <b className="tabular-nums">{formatChance(row.best_node.chance)}</b>
          </span>
        )}
      </div>
    </div>
  );
}

const Row = memo(function Row({ row, open, onToggle, onInspect }: {
  row: RelicAdvisorRow; open: boolean; onToggle: (name: string) => void; onInspect: Inspect;
}) {
  const [label, tone] = VERDICTS[row.verdict] ?? VERDICTS.noData;
  return (
    <div role="rowgroup" className={`border-t border-border/40 ${LAZY}`}>
      <div role="row" className={`${COLUMNS} py-1 hover:bg-white/5`}>
        <span role="cell" className="flex flex-wrap items-center gap-1">
          <span className="font-semibold">{row.name}</span>
          {row.vaulted && <span className="orokin-badge text-vaulted">Vaulted</span>}
          {row.owned.total > 0 && <span className="orokin-badge text-owned" title={ownedTitle(row.owned)}>×{row.owned.total}</span>}
        </span>
        <span role="cell"><span className={`orokin-badge ${tone}`} title={row.verdict_reason}>{label}</span></span>
        <span role="cell" className="text-right">{ev(row.solo_intact_ev)}</span>
        <span role="cell" className="text-right font-bold text-price-platinum">{ev(row.radshare_ev)}</span>
        <span role="cell" className="text-right" title="Expected platinum added by 100 void traces in a squad of four">
          {signed(row.trace_gain_radshare)}
        </span>
        <span role="cell" className="text-right">
          {formatPlat(row.sealed_intact_price)}
          {row.sealed_radiant_price != null && (
            <span className="block text-10 text-refinement-radiant">rad {formatPlat(row.sealed_radiant_price)}</span>
          )}
        </span>
        <span role="cell" className="text-right text-ducat" title="Expected ducats from opening solo Intact">
          {row.solo_intact_ducats.toFixed(0)}
        </span>
        <span role="cell" className="truncate" title={row.top_reward ?? undefined}>
          {row.top_reward ? <>{row.top_reward} <span className="text-muted">· {formatPlat(row.top_reward_price)}</span></> : "—"}
        </span>
        <span role="cell" className="text-right">
          <button className={BTN} aria-expanded={open} onClick={() => onToggle(row.name)}>Details</button>
        </span>
      </div>
      {open && <Details row={row} onInspect={onInspect} />}
    </div>
  );
});

export function RelicAdvisor({ report, onInspect }: { report: MarketIntelReport; onInspect: Inspect }) {
  const rows = report.relic_advisor;
  const summary = useMemo(() => summarizeOwnedRelics(rows), [rows]);
  // `null` follows the inventory: what you own, or everything when you own nothing.
  const [mode, setMode] = useState<"owned" | "all" | null>(null);
  const [filter, setFilter] = useState<Omit<RelicFilter, "onlyOwned">>(
    { query: "", tier: "", vaulted: "all", verdict: "all", sortBy: "radshare" });
  const [limit, setLimit] = useState(PAGE);
  const [open, setOpen] = useState<string | null>(null);
  const onlyOwned = summary.total > 0 && mode !== "all";

  const tiers = useMemo(() => RELIC_TIERS.filter(t => rows.some(r => r.tier === t))
    .concat([...new Set(rows.map(r => r.tier))].filter(t => !RELIC_TIERS.includes(t))), [rows]);
  const tier = stillOffered(filter.tier, tiers, "");
  const shown = useMemo(() => filterRelicAdvisor(rows, { ...filter, tier, onlyOwned }), [rows, filter, tier, onlyOwned]);
  const toggle = useCallback((name: string) => setOpen(current => (current === name ? null : name)), []);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<typeof filter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };
  const best = summary.bestRoi;

  return (
    <Panel title="Relic Advisor" hint={`${counted(shown.length, "relic")} · open or sell?`}>
      <div className="mb-2 grid grid-cols-2 gap-2 min-[980px]:grid-cols-4">
        <Kpi label="Inventory Relics" value={formatCompact(summary.total)}
          note={`${summary.intact} Intact · ${summary.radiant} Radiant`} />
        <Kpi label="Sealed Sale Value" value={formatPlat(summary.sealedValue)} tone="text-price-platinum"
          note="if all are sold unopened" title="Exceptional and Flawless relics are counted at the Intact price." />
        <Kpi label="4-Player Radshare Potential" value={formatPlat(summary.radsharePotential)} tone="text-void-teal"
          note="if all are Radiant and opened as a squad" title="Expected best reward per relic; void trace cost is not included." />
        <Kpi label="Best Refinement (Trace ROI)" value={best?.name ?? "—"} tone="text-orokin-bright"
          note={best ? `${signed(best.trace_gain_radshare)} / 100 traces` : "no relics to refine"} />
      </div>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <div role="group" aria-label="Scope" className="flex gap-1">
          {([["owned", "My Inventory"], ["all", "All Relics"]] as const).map(([id, name]) => {
            const active = (id === "owned") === onlyOwned;
            return (
              <button key={id} aria-pressed={active} disabled={id === "owned" && summary.total === 0}
                onClick={() => { setMode(id); setLimit(PAGE); }}
                className={`${BTN} ${active ? "border-orokin/70 bg-orokin/12 text-orokin-bright" : ""}`}>
                {name}
              </button>
            );
          })}
        </div>
        <Select value={tier} onChange={next => change({ tier: next })} label="Era"
          options={[["", "All eras"], ...tiers.map((t): [string, string] => [t, t])]} />
        <Select value={filter.vaulted} onChange={vaulted => change({ vaulted })} label="Status"
          options={[["all", "All statuses"], ["vaulted", "Vaulted"], ["open", "Unvaulted"]]} />
        <Select value={filter.verdict} onChange={verdict => change({ verdict })} label="Verdict" options={[
          ["all", "All verdicts"], ["radshare", "Radshare"], ["sellSealed", "Sell Sealed"],
          ["openIntact", "Open Intact"], ["ducatFodder", "Ducat Fodder"],
        ]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Search relic or Prime part…" />
        <Select<RelicSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sort" options={[
          ["radshare", "Radshare EV"], ["roi", "Trace ROI"], ["sealed", "Sealed Price"], ["soloRadiant", "Solo Radiant EV"],
          ["soloIntact", "Solo Intact EV"], ["ducats", "Ducat EV"], ["owned", "Owned Count"],
        ]} />
      </div>

      {rows.length > 0 && summary.total === 0 && (
        <p className="mb-2 text-11 text-muted">
          No relics found in the FrameForge inventory cache; showing all relics.
        </p>
      )}

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "Could not load the relic or mission table; press Refresh to try again." : "No matching relics."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Relic verdicts" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Relic</span>
              <span role="columnheader">Verdict</span>
              <span role="columnheader" className="text-right">Solo Intact</span>
              <span role="columnheader" className="text-right">4-Player Radshare</span>
              <span role="columnheader" className="text-right" title="Gain from refining in a squad of four">Refining (+p/100t)</span>
              <span role="columnheader" className="text-right">Sealed Price</span>
              <span role="columnheader" className="text-right">Ducat EV</span>
              <span role="columnheader">Top Reward</span>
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
    </Panel>
  );
}
