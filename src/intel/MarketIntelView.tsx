import { lazy, memo, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Empty, Panel } from "../seller/cards";
import type { InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import {
  buildDonutSlices, CATEGORY_COLORS, formatCompact, formatPlat, windowChange, type Metric, type WindowDays,
} from "./helpers";
import { Leaders as LeadersTemplate, Segments } from "./templates";
import type { CategoryShare, IntelCategory, MarketIntelReport } from "./types";

// Memoized, all of them: the metric, a refresh under way and hiding the window are not their concern.
const Leaders = memo(LeadersTemplate);
// The code of these, and with it their requests, only comes once the template is opened.
const BaroSyndicate = lazy(() => import("./baroSyndicate").then(m => ({ default: memo(m.BaroSyndicate) })));
const EndoVosfor = lazy(() => import("./endoVosfor").then(m => ({ default: memo(m.EndoVosfor) })));
const FarmPlanner = lazy(() => import("./farmPlanner").then(m => ({ default: memo(m.FarmPlanner) })));
const ModFarms = lazy(() => import("./dropFarms").then(m => ({ default: memo(m.ModFarms) })));
const MyRivens = lazy(() => import("./rivens").then(m => ({ default: memo(m.MyRivens) })));
const PrimeFarms = lazy(() => import("./dropFarms").then(m => ({ default: memo(m.PrimeFarms) })));
const RelicAdvisor = lazy(() => import("./relicAdvisor").then(m => ({ default: memo(m.RelicAdvisor) })));
const ResurgenceLich = lazy(() => import("./resurgenceLich").then(m => ({ default: memo(m.ResurgenceLich) })));
const RivenMarket = lazy(() => import("./rivens").then(m => ({ default: memo(m.RivenMarket) })));
const SetArbitrage = lazy(() => import("./setArbitrage").then(m => ({ default: memo(m.SetArbitrage) })));
const StockpileAdvisor = lazy(() => import("./stockpileAdvisor").then(m => ({ default: memo(m.StockpileAdvisor) })));
const FissuresWorldTemplate = lazy(() => import("./fissuresWorld").then(m => ({ default: memo(m.FissuresWorldTemplate) })));

type Template = "leaders" | "prime" | "mods" | "rivens" | "mine" | "relics" | "sets" | "stockpile" | "baro" | "endo" | "resurgence" | "farm"
  | "fissures";

const TEMPLATES: [Template, string][] = [
  ["leaders", "📊 Piyasa Liderleri"],
  ["prime", "💎 Prime & Relic Farm"],
  ["mods", "⚡ Kârlı Mod Farm"],
  ["rivens", "🔥 Canlı Riven Piyasası"],
  ["mine", "🎒 Rivenlerim & Hesaplayıcı"],
  ["relics", "🔮 Relic Danışmanı"],
  ["sets", "⚖️ Set vs Parça"],
  ["stockpile", "📈 Stokla & Grafikler"],
  ["baro", "🏛️ Sendika & Baro"],
  ["endo", "⚡ Endo & Vosfor"],
  ["resurgence", "👑 Resurgence & Lich"],
  ["farm", "⏱️ Platin/Saat Farm"],
  ["fissures", "🌀 Canlı Fissure & Döngüler"],
];

function Shares({ shares, metric }: { shares: CategoryShare[]; metric: Metric }) {
  const [hovered, setHovered] = useState<IntelCategory | null>(null);
  const slices = buildDonutSlices(shares, metric);
  const focus = slices.find(s => s.category === hovered);
  const total = focus?.value ?? slices.reduce((sum, s) => sum + s.value, 0);
  const unit = metric === "turnover" ? "p" : " adet";
  // A sliver of the surface between neighbours.
  const gap = slices.length > 1 ? 0.6 : 0;

  return (
    <div className="flex flex-wrap items-center gap-4">
      <div className="relative size-48 shrink-0">
        <svg viewBox="0 0 42 42" className="size-full -rotate-90" role="img"
          aria-label={slices.map(s => `${s.label} %${s.pct.toFixed(1)}`).join(", ")}>
          {/* r = 100 / 2π, so dash lengths are percentages. */}
          <circle cx="21" cy="21" r="15.9155" fill="none" stroke="var(--color-border)" strokeWidth="0.5" />
          {slices.map(s => {
            const dash = Math.max(s.pct - gap, 0.2);
            return (
              <circle key={s.category} cx="21" cy="21" r="15.9155" fill="none" stroke={s.color}
                strokeWidth={hovered === s.category ? 7 : 5.5} strokeDasharray={`${dash} ${100 - dash}`} strokeDashoffset={-s.offset}
                onMouseEnter={() => setHovered(s.category)} onMouseLeave={() => setHovered(null)}>
                <title>{`${s.label}: %${s.pct.toFixed(1)} · ${formatCompact(s.value)}${unit}`}</title>
              </circle>
            );
          })}
        </svg>
        <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center text-center">
          <span className="text-22 font-bold text-orokin-bright tabular-nums">{formatCompact(total)}</span>
          <span className="text-10 text-muted">{focus?.label ?? (metric === "turnover" ? "platin cirosu" : "işlem hacmi")}</span>
        </div>
      </div>
      <table className="min-w-80 flex-1 text-12 tabular-nums">
        <thead className="sr-only">
          <tr><th>Kategori</th><th>Pay</th><th>Çubuk</th><th>Ortalama birim fiyat</th><th>Eşya sayısı</th></tr>
        </thead>
        <tbody>
          {shares.map(s => {
            const pct = metric === "turnover" ? s.turnover_pct : s.volume_pct;
            return (
              <tr key={s.category} className={hovered === s.category ? "bg-white/8" : ""}
                onMouseEnter={() => setHovered(s.category)} onMouseLeave={() => setHovered(null)}>
                <td className="whitespace-nowrap py-0.5 pr-2">
                  <span className="mr-1.5 inline-block size-2.5 rounded-2" style={{ background: CATEGORY_COLORS[s.category] }} />
                  {s.label}
                </td>
                <td className="w-12 text-right font-bold">%{pct.toFixed(1)}</td>
                <td className="w-full px-2">
                  <div className="h-1.5 overflow-hidden rounded-full bg-white/8">
                    <div className="h-full rounded-full" style={{ width: `${Math.min(pct, 100)}%`, background: CATEGORY_COLORS[s.category] }} />
                  </div>
                </td>
                <td className="whitespace-nowrap text-right text-price-platinum" title="Ortalama birim fiyat">ort. {formatPlat(s.avg_price)}</td>
                <td className="whitespace-nowrap pl-2 text-right text-muted">{formatCompact(s.item_count)} eşya</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function sourceBadge(report: MarketIntelReport) {
  if (report.price_source === "relics.run") return `relics.run · ${report.sampled_days} gün`;
  return report.price_source === "mirror" ? "Fiyat aynası" : "Fiyat verisi yok";
}

/** Mounted when the tab is first opened: until then it costs no memory and no request. */
function MarketIntelView({ onInspect, visible = true }: {
  onInspect: (item: InspectedItem) => void;
  /** Off while another page is open: the view stays mounted, its clocks stop. */
  visible?: boolean;
}) {
  const [windowDays, setWindowDays] = useState<WindowDays>(7);
  const [metric, setMetric] = useState<Metric>("turnover");
  const [template, setTemplate] = useState<Template>("leaders");
  const [report, setReport] = useState<MarketIntelReport | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // Only the newest request may answer.
  const latest = useRef(0);
  /** From a forced refresh until a report arrives, whichever request brings it. */
  const refreshing = useRef(false);

  const load = useCallback((days: WindowDays, forceRefresh: boolean) => {
    const id = ++latest.current;
    if (forceRefresh) refreshing.current = true;
    setLoading(true);
    setError(null);
    invoke<MarketIntelReport>("market_intel_load", { windowDays: days, forceRefresh })
      .then(next => {
        if (id !== latest.current) return;
        refreshing.current = false;
        setReport(next);
      })
      .catch(e => { if (id === latest.current) setError(String(e)); })
      .finally(() => { if (id === latest.current) setLoading(false); });
  }, []);
  useEffect(() => load(7, false), [load]);

  const choose = (days: WindowDays) => {
    const change = windowChange(days, {
      chosen: windowDays, shown: report?.window_days ?? null, failed: error !== null, refreshing: refreshing.current,
    });
    if (change === "keep") return;
    setWindowDays(days);
    if (change === "load") return load(days, false);
    // The answer under way, a report of thousands of rows, is no longer wanted.
    latest.current++;
    setLoading(false);
    setError(null);
  };

  return (
    <div className="h-full space-y-2 overflow-y-auto p-2">
      <div className="flex flex-wrap items-center gap-2">
        <Segments value={windowDays} onChange={choose} label="Dönem" options={[[7, "1 Hafta (7 Gün)"], [30, "1 Ay (30 Gün)"]]} />
        <Segments value={metric} onChange={setMetric} label="Metrik"
          options={[["turnover", "Platin Cirosu (%)"], ["volume", "İşlem Hacmi (%)"]]} />
        <span className="ml-auto flex items-center gap-2">
          {loading && <span className="text-11 text-muted" role="status">Yükleniyor…</span>}
          {report && <span className="orokin-badge text-void-teal">{sourceBadge(report)}</span>}
          <button className={BTN} disabled={loading} onClick={() => load(windowDays, true)}>Yenile</button>
        </span>
      </div>

      {error && <div className="rounded-6 border border-danger/40 bg-danger/10 px-3 py-1.5 text-12 text-danger">{error}</div>}
      {report && report.notes.length > 0 && (
        <ul className="rounded-6 border border-warning/40 bg-warning/10 px-3 py-1.5 text-11 text-warning">
          {report.notes.map(note => <li key={note}>{note}</li>)}
        </ul>
      )}

      {!report ? (
        <Empty>{loading ? "Piyasa verisi hazırlanıyor. İlk açılışta indirme biraz sürebilir." : "Piyasa verisi alınamadı; Yenile ile tekrar deneyin."}</Empty>
      ) : (
        <>
          <Panel title="Piyasa Payı" hint={`son ${report.window_days} günün tahmini${metric === "turnover" ? " platin cirosu" : " işlem hacmi"}`}>
            <Shares shares={report.category_shares} metric={metric} />
          </Panel>
          <nav className="flex flex-wrap gap-1" aria-label="Şablonlar">
            {TEMPLATES.map(([id, label]) => (
              <button key={id} onClick={() => setTemplate(id)} aria-current={template === id ? "page" : undefined}
                className={`${BTN} font-semibold ${template === id ? "border-orokin/70 bg-orokin/12 text-orokin-bright" : ""}`}>
                {label}
              </button>
            ))}
          </nav>
          {template === "leaders" && <Leaders report={report} onInspect={onInspect} />}
          <Suspense fallback={<Empty>Yükleniyor…</Empty>}>
            {template === "prime" && <PrimeFarms report={report} onInspect={onInspect} />}
            {template === "mods" && <ModFarms report={report} onInspect={onInspect} />}
            {template === "rivens" && <RivenMarket report={report} />}
            {template === "mine" && <MyRivens report={report} />}
            {template === "relics" && <RelicAdvisor report={report} onInspect={onInspect} />}
            {template === "sets" && <SetArbitrage report={report} onInspect={onInspect} />}
            {template === "stockpile" && <StockpileAdvisor report={report} onInspect={onInspect} />}
            {template === "baro" && <BaroSyndicate report={report} onInspect={onInspect} visible={visible} />}
            {template === "endo" && <EndoVosfor report={report} onInspect={onInspect} />}
            {template === "resurgence" && <ResurgenceLich varzia={report.varzia} onInspect={onInspect} visible={visible} />}
            {template === "farm" && <FarmPlanner rows={report.mission_farms} onInspect={onInspect} />}
            {template === "fissures" && <FissuresWorldTemplate relics={report.relic_advisor} onInspect={onInspect} visible={visible} />}
          </Suspense>
        </>
      )}
    </div>
  );
}

export default memo(MarketIntelView);
