// Two templates of the market guide: where the most profitable prime parts and mods drop.
import { useMemo, useState } from "react";
import { Empty, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { filterModFarms, filterPrimeFarms, type ModSort } from "./dropFarmHelpers";
import { counted, formatChance, formatCompact, formatPlat } from "./helpers";
import { LAZY, Search, Select } from "./templates";
import type { MarketIntelReport } from "./types";

type Props = { report: MarketIntelReport; onInspect: (item: InspectedItem) => void };

// ─── 2. Prime & relic farm ────────────────────────────────────────────────────

export function PrimeFarms({ report, onInspect }: Props) {
  const [query, setQuery] = useState("");
  const [openOnly, setOpenOnly] = useState(true);
  const rows = useMemo(() => filterPrimeFarms(report.prime_farms, query, openOnly), [report, query, openOnly]);
  return (
    <Panel title="Prime & Relic Farm" hint={`${counted(rows.length, "part")} · most profitable first`}>
      <div className="mb-2 flex flex-wrap items-center gap-3">
        <Search value={query} onChange={setQuery} label="Search part or relic…" />
        <label className="flex cursor-pointer items-center gap-1.5 text-12">
          <input type="checkbox" checked={openOnly} onChange={e => setOpenOnly(e.target.checked)} className="accent-(--color-void-teal)" />
          Unvaulted Only (Farmable)
        </label>
      </div>
      {rows.length === 0 ? <Empty>No matching Prime parts.</Empty> : rows.map(row => (
        <article key={row.slug} className={`border-t border-border/50 py-1.5 ${LAZY}`}>
          <div className="flex flex-wrap items-center gap-x-3 text-12">
            <ItemName item={row} onInspect={onInspect} />
            <span className="font-bold text-price-platinum tabular-nums">{formatPlat(row.median)}</span>
            <span className="text-11 text-muted tabular-nums">volume {formatCompact(row.volume)}</span>
            <span className={`orokin-badge ${row.vaulted ? "text-vaulted" : "text-void-teal"}`}>
              {row.vaulted ? "Vaulted" : "Unvaulted"}
            </span>
          </div>
          <ul className="mt-0.5 text-11">
            {row.relics.map(r => (
              <li key={r.relic_name} className={`flex flex-wrap items-baseline gap-x-2 ${r.vaulted ? "text-inactive" : ""}`}>
                <span className="w-24 font-semibold">{r.relic_name}</span>
                <span className="text-muted tabular-nums">Intact {formatChance(r.intact_chance)} · Radiant {formatChance(r.radiant_chance)}</span>
                {r.best_node
                  ? <span className="text-void-teal">{r.best_node.location} · <b className="tabular-nums">{formatChance(r.best_node.chance)}</b></span>
                  : <span>Vaulted</span>}
              </li>
            ))}
          </ul>
        </article>
      ))}
    </Panel>
  );
}

// ─── 3. Mod farm ──────────────────────────────────────────────────────────────

export function ModFarms({ report, onInspect }: Props) {
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<ModSort>("score");
  const rows = useMemo(() => filterModFarms(report.mod_farms, query, sort), [report, query, sort]);
  return (
    <Panel title="Profitable Mod Farm" hint={`${counted(rows.length, "mod")} · sources with the highest drop chance`}>
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Search value={query} onChange={setQuery} label="Search mod, mission or enemy…" />
        <Select value={sort} onChange={setSort} label="Sort"
          options={[["score", "Profitability"], ["price", "Price"], ["volume", "Volume"]]} />
      </div>
      {rows.length === 0 ? <Empty>No matching mods.</Empty> : rows.map(row => (
        <article key={row.slug} className={`border-t border-border/50 py-1.5 ${LAZY}`}>
          <div className="flex flex-wrap items-center gap-x-3 text-12">
            <ItemName item={row} onInspect={onInspect} />
            <span className="font-bold text-price-platinum tabular-nums">{formatPlat(row.median)}</span>
            <span className="text-11 text-muted tabular-nums">volume {formatCompact(row.volume)}</span>
          </div>
          <ul className="mt-0.5 text-11">
            {row.sources.length === 0 && <li className="text-inactive">No source in the drop tables (may come from trading, syndicates or events).</li>}
            {row.sources.map(s => (
              <li key={s.location} className="flex flex-wrap gap-x-2">
                <span className="w-14 text-right font-bold text-void-teal tabular-nums">{formatChance(s.chance)}</span>
                <span className="text-muted">{s.location}</span>
              </li>
            ))}
          </ul>
        </article>
      ))}
    </Panel>
  );
}
