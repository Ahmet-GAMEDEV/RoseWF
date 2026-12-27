// The sixth template of the market guide: what a relic is worth opened or sealed.
import { memo, useCallback, useMemo, useState } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import type { InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import { formatChance, formatCompact, formatPlat, stillOffered } from "./helpers";
import { filterRelicAdvisor, RELIC_TIERS, summarizeOwnedRelics, type RelicFilter, type RelicSort } from "./relicHelpers";
import { LAZY, Search, Select } from "./templates";
import type { MarketIntelReport, RelicAdvisorRow, RelicVerdict } from "./types";

type Inspect = (item: InspectedItem) => void;

const PAGE = 50;
const COLUMNS = "grid grid-cols-[minmax(8rem,1.3fr)_6.5rem_repeat(5,minmax(4.5rem,1fr))_minmax(9rem,1.6fr)_4.5rem] items-center gap-x-2 px-2";

const VERDICTS: Record<RelicVerdict, [string, string]> = {
  radshare: ["Radshare Aç", "text-void-teal"],
  sellSealed: ["Kapalı Sat", "text-orokin"],
  openIntact: ["Intact Aç", "text-info"],
  ducatFodder: ["Dukatlık", "text-ducat"],
  noData: ["Veri Yok", "text-muted"],
};

const RARITY: Record<string, string> = {
  Common: "text-rarity-bronze",
  Uncommon: "text-rarity-silver",
  Rare: "text-rarity-gold",
};

/** Expected values are averages: a decimal matters on cheap relics. */
const ev = (n: number) => `${(Math.abs(n) < 0.05 ? 0 : n).toLocaleString("tr-TR", { maximumFractionDigits: 1 })}p`;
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
            <th className="text-left font-semibold">Ödül</th>
            <th className="text-right font-semibold">Intact → Radiant</th>
            <th className="text-right font-semibold">Fiyat</th>
            <th className="text-right font-semibold">Dukat</th>
          </tr>
        </thead>
        <tbody>
          {row.rewards.map(r => (
            <tr key={r.name} className="border-t border-border/30">
              <td className={`py-0.5 ${RARITY[r.rarity] ?? ""}`} title={r.rarity}>
                {r.slug
                  ? <button type="button" title="Canlı warframe.market emir defterini aç"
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
        <button className={BTN} onClick={() => sealed("intact")}>Intact relic pazarı</button>
        {row.sealed_radiant_price != null && <button className={BTN} onClick={() => sealed("radiant")}>Radiant relic pazarı</button>}
        <span className="text-muted tabular-nums">
          Solo Radiant {ev(row.solo_radiant_ev)} ({signed(row.trace_gain_solo)}) · 4'lü Intact {ev(row.intshare_ev)}
          {" · "}Dukat: Intact {row.solo_intact_ducats.toFixed(0)}, Radiant {row.solo_radiant_ducats.toFixed(0)}
        </span>
        {row.best_node && (
          <span className="ml-auto text-void-teal">
            En iyi farm: {row.best_node.location} · <b className="tabular-nums">{formatChance(row.best_node.chance)}</b>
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
        <span role="cell" className="text-right" title="4'lü takımda 100 void trace'in kattığı beklenen platin">
          {signed(row.trace_gain_radshare)}
        </span>
        <span role="cell" className="text-right">
          {formatPlat(row.sealed_intact_price)}
          {row.sealed_radiant_price != null && (
            <span className="block text-10 text-refinement-radiant">rad {formatPlat(row.sealed_radiant_price)}</span>
          )}
        </span>
        <span role="cell" className="text-right text-ducat" title="Solo Intact açılışta beklenen dukat">
          {row.solo_intact_ducats.toFixed(0)}
        </span>
        <span role="cell" className="truncate" title={row.top_reward ?? undefined}>
          {row.top_reward ? <>{row.top_reward} <span className="text-muted">· {formatPlat(row.top_reward_price)}</span></> : "—"}
        </span>
        <span role="cell" className="text-right">
          <button className={BTN} aria-expanded={open} onClick={() => onToggle(row.name)}>Detay</button>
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
    <Panel title="Relic Danışmanı" hint={`${shown.length} relic · aç mı, sat mı?`}>
      <div className="mb-2 grid grid-cols-2 gap-2 min-[980px]:grid-cols-4">
        <Kpi label="Envanter Relic" value={formatCompact(summary.total)}
          note={`${summary.intact} Intact · ${summary.radiant} Radiant`} />
        <Kpi label="Kapalı Satış Değeri" value={formatPlat(summary.sealedValue)} tone="text-price-platinum"
          note="hepsi açılmadan satılırsa" title="Exceptional ve Flawless relicler Intact fiyatından sayılır." />
        <Kpi label="4'lü Radshare Potansiyeli" value={formatPlat(summary.radsharePotential)} tone="text-void-teal"
          note="hepsi Radiant, takımca açılırsa" title="Relic başına beklenen en iyi ödül; void trace maliyeti dahil değildir." />
        <Kpi label="En İyi Arıtma (Trace ROI)" value={best?.name ?? "—"} tone="text-orokin-bright"
          note={best ? `${signed(best.trace_gain_radshare)} / 100 trace` : "arıtılacak relic yok"} />
      </div>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <div role="group" aria-label="Kapsam" className="flex gap-1">
          {([["owned", "Envanterimdekiler"], ["all", "Tüm Relicler"]] as const).map(([id, name]) => {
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
          options={[["", "Tüm Era'lar"], ...tiers.map((t): [string, string] => [t, t])]} />
        <Select value={filter.vaulted} onChange={vaulted => change({ vaulted })} label="Durum"
          options={[["all", "Tüm durumlar"], ["vaulted", "Vaulted"], ["open", "Açık"]]} />
        <Select value={filter.verdict} onChange={verdict => change({ verdict })} label="Karar" options={[
          ["all", "Tüm kararlar"], ["radshare", "Radshare Aç"], ["sellSealed", "Kapalı Sat"],
          ["openIntact", "Intact Aç"], ["ducatFodder", "Dukatlık"],
        ]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Relic veya Prime parça ara…" />
        <Select<RelicSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sıralama" options={[
          ["radshare", "Radshare EV"], ["roi", "Trace ROI"], ["sealed", "Kapalı Fiyat"], ["soloRadiant", "Solo Radiant EV"],
          ["soloIntact", "Solo Intact EV"], ["ducats", "Dukat EV"], ["owned", "Envanter Adedi"],
        ]} />
      </div>

      {rows.length > 0 && summary.total === 0 && (
        <p className="mb-2 text-11 text-muted">
          FrameForge envanter önbelleğinde relic bulunamadı; tüm relicler gösteriliyor.
        </p>
      )}

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "Relic veya görev tablosu alınamadı; Yenile ile tekrar deneyin." : "Eşleşen relic yok."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Relic kararları" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Relic</span>
              <span role="columnheader">Karar</span>
              <span role="columnheader" className="text-right">Solo Intact</span>
              <span role="columnheader" className="text-right">4'lü Radshare</span>
              <span role="columnheader" className="text-right" title="4'lü takımda arıtmanın kazancı">Arıtma (+p/100t)</span>
              <span role="columnheader" className="text-right">Kapalı Fiyat</span>
              <span role="columnheader" className="text-right">Dukat EV</span>
              <span role="columnheader">En Değerli Ödül</span>
              <span role="columnheader"><span className="sr-only">Ayrıntı</span></span>
            </div>
            {shown.slice(0, limit).map(row => (
              <Row key={row.name} row={row} open={open === row.name} onToggle={toggle} onInspect={onInspect} />
            ))}
          </div>
        </div>
      )}
      {shown.length > limit && (
        <div className="mt-2 flex justify-center gap-2">
          <button className={BTN} onClick={() => setLimit(limit + PAGE)}>Daha fazla göster (+{PAGE})</button>
          <button className={BTN} onClick={() => setLimit(shown.length)}>Tümü ({shown.length})</button>
        </div>
      )}
    </Panel>
  );
}
