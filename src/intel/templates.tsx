// The five profit templates of the market guide. Only the chosen one is mounted.
import { Fragment, useMemo, useState, type ReactNode } from "react";
import { Empty, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { BTN, NUM, TH } from "../seller/tableTools";
import {
  estimateManualRiven, filterModFarms, filterPrimeFarms, filterRivens, formatChance, formatCompact, formatPlat,
  RIVEN_TYPES, type ModSort, type RivenSort,
} from "./helpers";
import { LiveRivens } from "./liveRivens";
import type { MarketIntelReport, MarketMover, OwnedRivenValuation, RivenMarketRow } from "./types";

type Inspect = (item: InspectedItem) => void;
type Props = { report: MarketIntelReport; onInspect: Inspect };

const FIELD = "rounded-6 border border-border bg-background px-2 py-1 text-12 text-foreground outline-none focus:border-orokin/60";
/** Rows off screen are not laid out or painted. */
export const LAZY = "[content-visibility:auto] [contain-intrinsic-size:auto_64px]";

const shortType = (itemType: string) => itemType.replace(" Riven Mod", "");
const rivenKey = (row: RivenMarketRow) => `${row.weapon_slug}|${row.item_type}`;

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

function LiveButton({ open, onClick }: { open: boolean; onClick: () => void }) {
  return (
    <button className={`${BTN} whitespace-nowrap ${open ? "border-void-teal/70 text-void-teal" : ""}`} aria-expanded={open} onClick={onClick}>
      Canlı WFM
    </button>
  );
}

// ─── 1. Leaders ───────────────────────────────────────────────────────────────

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

// ─── 2. Prime & relic farm ────────────────────────────────────────────────────

export function PrimeFarms({ report, onInspect }: Props) {
  const [query, setQuery] = useState("");
  const [openOnly, setOpenOnly] = useState(true);
  const rows = useMemo(() => filterPrimeFarms(report.prime_farms, query, openOnly), [report, query, openOnly]);
  return (
    <Panel title="Prime & Relic Farm" hint={`${rows.length} parça · en kârlıdan`}>
      <div className="mb-2 flex flex-wrap items-center gap-3">
        <Search value={query} onChange={setQuery} label="Parça veya relic ara…" />
        <label className="flex cursor-pointer items-center gap-1.5 text-12">
          <input type="checkbox" checked={openOnly} onChange={e => setOpenOnly(e.target.checked)} className="accent-(--color-void-teal)" />
          Sadece Açık (Farm Edilebilir)
        </label>
      </div>
      {rows.length === 0 ? <Empty>Eşleşen Prime parça yok.</Empty> : rows.map(row => (
        <article key={row.slug} className={`border-t border-border/50 py-1.5 ${LAZY}`}>
          <div className="flex flex-wrap items-center gap-x-3 text-12">
            <ItemName item={row} onInspect={onInspect} />
            <span className="font-bold text-price-platinum tabular-nums">{formatPlat(row.median)}</span>
            <span className="text-11 text-muted tabular-nums">hacim {formatCompact(row.volume)}</span>
            <span className={`orokin-badge ${row.vaulted ? "text-vaulted" : "text-void-teal"}`}>
              {row.vaulted ? "Kasa (Vaulted)" : "Açık"}
            </span>
          </div>
          <ul className="mt-0.5 text-11">
            {row.relics.map(r => (
              <li key={r.relic_name} className={`flex flex-wrap items-baseline gap-x-2 ${r.vaulted ? "text-inactive" : ""}`}>
                <span className="w-24 font-semibold">{r.relic_name}</span>
                <span className="text-muted tabular-nums">Intact {formatChance(r.intact_chance)} · Radiant {formatChance(r.radiant_chance)}</span>
                {r.best_node
                  ? <span className="text-void-teal">{r.best_node.location} · <b className="tabular-nums">{formatChance(r.best_node.chance)}</b></span>
                  : <span>Kasada</span>}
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
    <Panel title="Kârlı Mod Farm" hint={`${rows.length} mod · en yüksek oranlı kaynaklar`}>
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Search value={query} onChange={setQuery} label="Mod, görev veya düşman ara…" />
        <Select value={sort} onChange={setSort} label="Sıralama"
          options={[["score", "Kârlılık"], ["price", "Fiyat"], ["volume", "Hacim"]]} />
      </div>
      {rows.length === 0 ? <Empty>Eşleşen mod yok.</Empty> : rows.map(row => (
        <article key={row.slug} className={`border-t border-border/50 py-1.5 ${LAZY}`}>
          <div className="flex flex-wrap items-center gap-x-3 text-12">
            <ItemName item={row} onInspect={onInspect} />
            <span className="font-bold text-price-platinum tabular-nums">{formatPlat(row.median)}</span>
            <span className="text-11 text-muted tabular-nums">hacim {formatCompact(row.volume)}</span>
          </div>
          <ul className="mt-0.5 text-11">
            {row.sources.length === 0 && <li className="text-inactive">Drop tablolarında kaynak yok (takas, sendika veya etkinlik olabilir).</li>}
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

// ─── 4. Riven market ──────────────────────────────────────────────────────────

const PAGE = 50;

export function RivenMarket({ report }: { report: MarketIntelReport }) {
  const [query, setQuery] = useState("");
  const [type, setType] = useState("");
  const [sort, setSort] = useState<RivenSort>("headline");
  const [limit, setLimit] = useState(PAGE);
  const [live, setLive] = useState<string | null>(null);
  const rows = useMemo(() => filterRivens(report.riven_market, query, type, sort), [report, query, type, sort]);
  /** A new filter starts from the first page again. */
  const restart = <T,>(set: (v: T) => void) => (value: T) => { set(value); setLimit(PAGE); };

  return (
    <Panel title="Canlı Riven Piyasası" hint={`${rows.length} silah · DE haftalık takas verisi`}>
      {report.veiled_rivens.length > 0 && (
        <div className="mb-2 flex flex-wrap items-center gap-1.5 text-11">
          <span className="orokin-eyebrow">Kapalı riven tabanı</span>
          {report.veiled_rivens.map(v => (
            <span key={v.item_type} className="orokin-badge text-orokin" title={`${formatPlat(v.min)} – ${formatPlat(v.max)}`}>
              {shortType(v.item_type)} <b className="tabular-nums">{formatPlat(v.median)}</b>
            </span>
          ))}
        </div>
      )}
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Search value={query} onChange={restart(setQuery)} label="Silah ara…" />
        <Select value={type} onChange={restart(setType)} label="Riven türü"
          options={[["", "Tümü"], ...RIVEN_TYPES.map((t): [string, string] => [t, t])]} />
        <Select value={sort} onChange={restart(setSort)} label="Sıralama" options={[
          ["headline", "Başlık Fiyatı"], ["popularity", "Popülerlik"], ["unrolled", "Unrolled"], ["rolled", "Rolled"], ["max", "Maks."],
        ]} />
      </div>
      {rows.length === 0 ? <Empty>Eşleşen silah yok.</Empty> : (
        <table className="w-full text-12">
          <thead>
            <tr>
              <th className={TH}>Silah</th>
              <th className={`${TH} ${NUM}`}>Unrolled</th>
              <th className={`${TH} ${NUM}`}>Rolled</th>
              <th className={`${TH} ${NUM}`}>Maks.</th>
              <th className={`${TH} ${NUM}`} title="DE'nin haftalık popülerlik puanı">Popülerlik</th>
              <th className={TH}><span className="sr-only">Canlı ilanlar</span></th>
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
          <button className={BTN} onClick={() => setLimit(limit + PAGE)}>Daha fazla göster (+{PAGE})</button>
          <button className={BTN} onClick={() => setLimit(rows.length)}>Tümü ({rows.length})</button>
        </div>
      )}
    </Panel>
  );
}

// ─── 5. My rivens and the calculator ──────────────────────────────────────────

function Band({ min, typical, high }: { min: number | null; typical: number | null; high: number | null }) {
  if (typical == null) return <span className="text-muted">Tahmin yok</span>;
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
    <Panel title="Envanterimdeki Rivenler" hint="düşük – tipik – yüksek tahmin">
      {rivens.length === 0 ? (
        <Empty>FrameForge önbelleğinde riven bulunamadı. Aşağıdaki hesaplayıcı her silah için yine de çalışır.</Empty>
      ) : rivens.map((r, i) => {
        const id = `${r.item_id}:${i}`;
        const weapon = r.weapon;
        const slug = r.veiled ? null : r.weapon_slug;
        return (
          <article key={id} className={`border-t border-border/50 py-1.5 text-12 ${LAZY}`}>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <span className="min-w-48 flex-1">
                <span className="font-semibold">{weapon ?? shortType(r.item_type)}</span>
                <span className="ml-2 text-riven-card">{r.veiled ? "Kapalı riven" : r.mod_name}</span>
                {r.count > 1 && <span className="ml-1 text-muted">×{r.count}</span>}
                <span className="block text-11 text-muted">
                  {r.veiled ? shortType(r.item_type) : `${r.rerolls} roll · ${r.buffs.length} pozitif / ${r.curses.length} negatif`}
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
    <Panel title="Anlık Riven Fiyat Hesaplayıcı" hint="FrameForge önbelleği gerekmez">
      <div className="flex flex-wrap items-center gap-2">
        <Search value={query} onChange={setQuery} label="Silah ara ve seç…" />
        <Select value={rolled} onChange={setRolled} label="Roll durumu" options={[["no", "Unrolled"], ["yes", "Rolled"]]} />
        <Select value={buffs} onChange={setBuffs} label="Pozitif stat sayısı" options={[["2", "2 pozitif"], ["3", "3 pozitif"]]} />
        <Select value={curses} onChange={setCurses} label="Negatif stat sayısı" options={[["0", "Negatif yok"], ["1", "1 negatif"]]} />
      </div>
      {query.trim() && (
        <div className="mt-2 flex flex-wrap gap-1">
          {matches.length === 0 && <span className="text-11 text-muted">Eşleşen silah yok.</span>}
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
          {market.length === 0 ? "Haftalık riven verisi alınamadı; Yenile ile tekrar deneyin." : "Tahmin için bir silah seçin."}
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
