// The controls that the templates of the market guide share, and the template that opens first.
import type { ReactNode } from "react";
import { Empty, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { formatCompact, formatPlat } from "./helpers";
import type { MarketIntelReport, MarketMover } from "./types";

type Inspect = (item: InspectedItem) => void;
type Props = { report: MarketIntelReport; onInspect: Inspect };

const FIELD = "rounded-6 border border-border bg-background px-2 py-1 text-12 text-foreground outline-none focus:border-orokin/60";
/** Rows off screen are not laid out or painted. */
export const LAZY = "[content-visibility:auto] [contain-intrinsic-size:auto_64px]";

export function Search({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  return <input type="search" value={value} placeholder={label} aria-label={label}
    onChange={e => onChange(e.target.value)} className={`w-52 ${FIELD}`} />;
}

export function Select<T extends string>({ value, onChange, label, options }: {
  value: T; onChange: (v: T) => void; label: string; options: [T, string][];
}) {
  return (
    <select value={value} aria-label={label} title={label} onChange={e => onChange(e.target.value as T)}
      className={`cursor-pointer ${FIELD}`}>
      {options.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
    </select>
  );
}

export function Segments<T extends string | number>({ value, onChange, label, options }: {
  value: T; onChange: (v: T) => void; label: string; options: [T, string][];
}) {
  return (
    <div role="group" aria-label={label} className="flex overflow-hidden rounded-6 border border-border">
      {options.map(([id, name]) => (
        <button key={id} onClick={() => onChange(id)} aria-pressed={value === id}
          className={`cursor-pointer px-2.5 py-1 text-12 font-semibold transition-colors ${value === id
            ? "bg-orokin/18 text-orokin-bright" : "text-muted hover:text-foreground"}`}>
          {name}
        </button>
      ))}
    </div>
  );
}

// ─── Leaders ──────────────────────────────────────────────────────────────────

function MoverList({ title, hint, rows, figure, onInspect }: {
  title: string; hint: string; rows: MarketMover[]; figure: (m: MarketMover) => ReactNode; onInspect: Inspect;
}) {
  return (
    <Panel title={title} hint={hint}>
      {rows.length === 0 ? <Empty>Veri yok.</Empty> : (
        <ol>
          {rows.map((m, i) => (
            <li key={m.name} className="flex items-center gap-2 rounded-6 px-1 py-1 text-12 hover:bg-white/5">
              <span className="w-5 shrink-0 text-right text-11 text-muted tabular-nums">{i + 1}</span>
              {/* Riven rows are trade statistics, not items with an order book. */}
              <span className="min-w-0 flex-1 truncate">
                <ItemName item={m} onInspect={m.category === "riven" ? undefined : onInspect} className="max-w-full truncate align-bottom" />
              </span>
              <span className="shrink-0 text-right tabular-nums">{figure(m)}</span>
            </li>
          ))}
        </ol>
      )}
    </Panel>
  );
}

export function Leaders({ report, onInspect }: Props) {
  const plat = (n: number) => <span className="text-price-platinum">{formatPlat(n)}</span>;
  return (
    <div className="grid grid-cols-1 gap-2 min-[980px]:grid-cols-3">
      <MoverList title="En Çok Satanlar" hint="adet" rows={report.top_by_volume} onInspect={onInspect}
        figure={m => <>{formatCompact(m.volume)} <span className="text-11 text-muted">· {plat(m.median)}</span></>} />
      <MoverList title="En Çok Ciro Dönenler" hint="toplam platin" rows={report.top_by_turnover} onInspect={onInspect}
        figure={m => <span className="text-orokin">{formatCompact(m.turnover)}p</span>} />
      <MoverList title="En Pahalı Eşyalar" hint="medyan fiyat" rows={report.top_by_price} onInspect={onInspect}
        figure={m => plat(m.median)} />
    </div>
  );
}
