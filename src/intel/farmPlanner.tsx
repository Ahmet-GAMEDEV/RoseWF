// The twelfth template of the market guide: which mission earns the most platinum per hour.
import { memo, useCallback, useMemo, useState } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import {
  effectiveEv, effectiveMinutes, effectivePlatPerHour, filterMissionFarms, summarizeMissionFarms,
  type FarmSort, type MissionDropSummary, type MissionFarmFilter, type MissionFarmRow, type RelicPricingMode, type SpeedPreset,
} from "./farmPlannerHelpers";
import { formatChance } from "./helpers";
import { LAZY, Search, Segments, Select } from "./templates";

type Inspect = (item: InspectedItem) => void;

const PAGE = 50;
const COLUMNS = "grid grid-cols-[minmax(12rem,1.8fr)_minmax(8rem,1fr)_minmax(7rem,1fr)_repeat(3,minmax(5.5rem,0.8fr))_4.5rem] items-center gap-x-2 px-2";

const decimal = (n: number) => n.toLocaleString("tr-TR", { maximumFractionDigits: 1 });
const plat = (n: number) => `${decimal(n)}p`;
const perHour = (n: number) => `${Math.round(n).toLocaleString("tr-TR")} p/saat`;
const minutes = (n: number) => `${decimal(n)} dk`;

/** One node can be listed once per cycle. */
const rowKey = (row: MissionFarmRow) => `${row.node}|${row.game_mode}|${row.cycle_label}`;

/** Relics are traded per refinement; missions drop them intact. */
const inspected = (slug: string, name: string): InspectedItem =>
  ({ slug, name, subtype: slug.endsWith("_relic") ? "intact" : null });

function Drops({ drops, onInspect }: { drops: MissionDropSummary[]; onInspect: Inspect }) {
  return (
    <div className="mx-2 mb-2 rounded-6 border border-border/60 bg-white/3 p-2 text-11">
      {drops.length === 0 ? <p className="text-muted">Bu görev için ödül kırılımı yok.</p> : (
        <table className="w-full tabular-nums">
          <thead className="text-muted">
            <tr>
              <th className="text-left font-semibold">Ödül</th>
              <th className="text-right font-semibold">Rotasyon</th>
              <th className="text-right font-semibold">Şans</th>
              <th className="text-right font-semibold">Değer</th>
            </tr>
          </thead>
          <tbody>
            {drops.map((d, i) => (
              <tr key={i} className="border-t border-border/30">
                <td className="py-0.5">
                  {d.slug ? <ItemName item={inspected(d.slug, d.name)} onInspect={onInspect} /> : d.name}
                </td>
                <td className="text-right">{d.rotation ?? "—"}</td>
                <td className="text-right">{formatChance(d.chance)}</td>
                <td className="text-right text-price-platinum">{d.value > 0 ? plat(d.value) : "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

const Row = memo(function Row({ row, id, mode, speed, open, onToggle, onInspect }: {
  row: MissionFarmRow; id: string; mode: RelicPricingMode; speed: SpeedPreset; open: boolean;
  onToggle: (id: string) => void; onInspect: Inspect;
}) {
  return (
    <div role="rowgroup" className={`border-t border-border/40 ${LAZY}`}>
      <div role="row" className={`${COLUMNS} cursor-pointer py-1.5 hover:bg-white/5`} onClick={() => onToggle(id)}>
        <span role="cell" className="font-semibold">{row.node}</span>
        <span role="cell"><span className="orokin-badge text-info">{row.game_mode}</span></span>
        <span role="cell" className="text-muted">{row.cycle_label}</span>
        <span role="cell" className="text-right">{minutes(effectiveMinutes(row, speed))}</span>
        <span role="cell" className="text-right text-price-platinum">{plat(effectiveEv(row, mode))}</span>
        <span role="cell" className="text-right font-bold text-orokin-bright">{perHour(effectivePlatPerHour(row, mode, speed))}</span>
        <span role="cell" className="text-right">
          {/* No handler of its own: the click, also from the keyboard, bubbles to the row. */}
          <button type="button" className={BTN} aria-expanded={open} aria-label={`${row.node} ödülleri`}>Ödüller</button>
        </span>
      </div>
      {open && <Drops drops={row.top_drops} onInspect={onInspect} />}
    </div>
  );
});

export function FarmPlanner({ rows, onInspect }: { rows: MissionFarmRow[]; onInspect: (item: InspectedItem) => void }) {
  const [mode, setMode] = useState<RelicPricingMode>("sealed");
  const [speed, setSpeed] = useState<SpeedPreset>(1);
  const [filter, setFilter] = useState<Pick<MissionFarmFilter, "query" | "gameMode" | "sortBy">>(
    { query: "", gameMode: "all", sortBy: "platPerHour" });
  const [limit, setLimit] = useState(PAGE);
  const [open, setOpen] = useState<string | null>(null);

  const gameModes = useMemo(() => [...new Set(rows.map(r => r.game_mode))].sort((a, b) => a.localeCompare(b, "tr")), [rows]);
  // A refresh may drop the chosen mode.
  const gameMode = gameModes.includes(filter.gameMode) ? filter.gameMode : "all";
  const shown = useMemo(() => filterMissionFarms(rows, { ...filter, gameMode, mode, speedFactor: speed }),
    [rows, filter, gameMode, mode, speed]);
  const { bestHourly, corruptedVault, bestQuickRun } = useMemo(() => summarizeMissionFarms(rows, mode, speed), [rows, mode, speed]);
  const toggle = useCallback((id: string) => setOpen(current => (current === id ? null : id)), []);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<typeof filter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };
  const rate = (row: MissionFarmRow) => perHour(effectivePlatPerHour(row, mode, speed));

  return (
    <Panel title="Platin / Saat Farm Planlayıcısı" hint={`${shown.length} görev · beklenen değer ÷ tahmini süre`}>
      <div className="mb-2 grid grid-cols-1 gap-2 min-[760px]:grid-cols-3">
        <Kpi label="#1 En Yüksek Platin / Saat" value={bestHourly?.node ?? "—"} tone="text-orokin-bright"
          note={bestHourly ? `${rate(bestHourly)} · ${bestHourly.game_mode}` : "değerli ödülü olan görev yok"}
          title={bestHourly ? `${bestHourly.node} · ${bestHourly.cycle_label}` : undefined} />
        <Kpi label="Corrupted Vault (Deimos)" tone="text-price-platinum"
          value={corruptedVault ? `${plat(effectiveEv(corruptedVault, mode))} / koşu` : "—"}
          note={corruptedVault ? `${rate(corruptedVault)} · ${minutes(effectiveMinutes(corruptedVault, speed))}` : "veri yok"}
          title={corruptedVault ? `${corruptedVault.node} · ${corruptedVault.cycle_label}` : undefined} />
        <Kpi label="En İyi Kısa Koşu (≤ 3 dk)" value={bestQuickRun?.node ?? "—"} tone="text-void-teal"
          note={bestQuickRun ? `${minutes(effectiveMinutes(bestQuickRun, speed))} · ${rate(bestQuickRun)}` : "bu hızda 3 dakikaya sığan görev yok"}
          title={bestQuickRun ? `${bestQuickRun.node} · ${bestQuickRun.cycle_label}` : undefined} />
      </div>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Segments<RelicPricingMode> value={mode} onChange={next => { setMode(next); setLimit(PAGE); }} label="Relic Değerleme Modu"
          options={[["sealed", "Kapalı Sat (Garanti)"], ["radshare", "4'lü Radshare (Potansiyel)"]]} />
        <Segments<SpeedPreset> value={speed} onChange={next => { setSpeed(next); setLimit(PAGE); }} label="Kişisel Hız Çarpanı"
          options={[[0.7, "⚡ Hızlı (0.7×)"], [1, "Normal (1.0×)"], [1.3, "Rahat (1.3×)"]]} />
        <Select value={gameMode} onChange={next => change({ gameMode: next })} label="Oyun Modu"
          options={[["all", "Tümü"], ...gameModes.map((m): [string, string] => [m, m])]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Nod, gezegen veya ödül ara…" />
        <Select<FarmSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sıralama" options={[
          ["platPerHour", "Platin / Saat"], ["evPerRun", "Koşu Başına EV"], ["estMinutes", "En Kısa Süre"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "Görev ödül tablosu alınamadı; Yenile ile tekrar deneyin." : "Eşleşen görev yok."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Görevlerin saatlik platin getirisi" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Görev</span>
              <span role="columnheader">Oyun Modu</span>
              <span role="columnheader">Döngü</span>
              <span role="columnheader" className="text-right" title="Kişisel hız çarpanı uygulanmış tahmini süre">Süre</span>
              <span role="columnheader" className="text-right" title="Bir koşudan beklenen ortalama platin değeri">EV / Koşu</span>
              <span role="columnheader" className="text-right">Platin / Saat</span>
              <span role="columnheader"><span className="sr-only">Ayrıntı</span></span>
            </div>
            {shown.slice(0, limit).map(row => {
              const id = rowKey(row);
              return <Row key={id} id={id} row={row} mode={mode} speed={speed} open={open === id} onToggle={toggle} onInspect={onInspect} />;
            })}
          </div>
        </div>
      )}
      {shown.length > limit && (
        <div className="mt-2 flex justify-center gap-2">
          <button className={BTN} onClick={() => setLimit(limit + PAGE)}>Daha fazla göster (+{PAGE})</button>
          <button className={BTN} onClick={() => setLimit(shown.length)}>Tümü ({shown.length})</button>
        </div>
      )}
      <p className="mt-2 text-10 text-muted">
        Süreler tahminidir ve değerler çok sayıda koşunun ortalamasıdır; satış için harcanan zaman dahil değildir.
        {mode === "radshare" && " Radshare potansiyeline relic açma süresi ve void trace maliyeti dahil değildir."}
      </p>
    </Panel>
  );
}
