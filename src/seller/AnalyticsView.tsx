import { memo, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Empty, Kpi, Panel } from "./cards";
import { downloadCsv, planToCsv, salesToCsv } from "./exportCsv";
import { BTN } from "./tableTools";
import { planLines } from "./insights";
import { KINDS, lineValue, signed, totalValue } from "./lines";
import type { DailyStat, Plan, Sale, SalesSummary, SellLine, TopSoldItem } from "./types";

const tone = (platinum: number) => (platinum >= 0 ? "text-price-platinum" : "text-danger");

/** The series is in UTC days, so it is formatted in UTC too. */
const dayName = (date: string, month: "2-digit" | "long") =>
  new Date(`${date}T00:00:00Z`).toLocaleDateString("tr-TR", { day: "numeric", month, timeZone: "UTC" });

const PLOT_TOP = 18;
const PLOT_HEIGHT = 150;
const HEIGHT = PLOT_TOP + PLOT_HEIGHT + 40;

function DailyChart({ series }: { series: DailyStat[] }) {
  if (series.length === 0) return null;
  const high = Math.max(0, ...series.map(d => d.platinum));
  const low = Math.min(0, ...series.map(d => d.platinum));
  const span = high - low || 1;
  const y = (platinum: number) => PLOT_TOP + ((high - platinum) / span) * PLOT_HEIGHT;
  const zero = y(0);
  const column = 100 / series.length;
  const marks = [...new Set([high, 0, low])];

  return (
    <div className="flex gap-1">
      <div className="relative w-10 shrink-0 text-10 text-muted tabular-nums" style={{ height: HEIGHT }} aria-hidden="true">
        {marks.map(v => <span key={v} className="absolute right-0 -translate-y-1/2" style={{ top: y(v) }}>{v}p</span>)}
      </div>
      <svg width="100%" height={HEIGHT} className="min-w-0 flex-1 overflow-visible" role="img" aria-label="Son 14 günün net platini">
        <defs>
          <linearGradient id="gain" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="var(--color-orokin-bright)" />
            <stop offset="1" stopColor="var(--color-success)" />
          </linearGradient>
        </defs>
        {marks.map(v => (
          <line key={v} x1="0" x2="100%" y1={y(v)} y2={y(v)}
            stroke={v === 0 ? "var(--color-border-strong)" : "var(--color-border)"} strokeDasharray={v === 0 ? undefined : "3 4"} />
        ))}
        {series.map((d, i) => {
          const gain = d.platinum > 0;
          const height = d.platinum === 0 ? 0 : Math.max(2, Math.abs(y(d.platinum) - zero));
          const x = `${(i + 0.2) * column}%`;
          const width = `${column * 0.6}%`;
          const fill = gain ? "url(#gain)" : "var(--color-danger)";
          const foot = Math.min(4, height);
          const middle = `${(i + 0.5) * column}%`;
          return (
            <g key={d.date} className="group">
              <title>{`${dayName(d.date, "long")} (UTC): ${signed(d.platinum)} · ${d.count} takas`}</title>
              {/* The whole column answers the pointer, not just the bar. */}
              <rect x={`${i * column}%`} y="0" width={`${column}%`} height={HEIGHT} fill="transparent" className="group-hover:fill-white/6" />
              {height > 0 && <>
                <rect x={x} width={width} y={gain ? zero - height : zero} height={height} rx="4" fill={fill} />
                {/* Squares off the end that sits on the zero line. */}
                <rect x={x} width={width} y={gain ? zero - foot : zero} height={foot}
                  fill={gain ? "var(--color-success)" : fill} />
              </>}
              <text x={middle} y={HEIGHT - 18} textAnchor="middle" fontSize="10"
                fill={i === series.length - 1 ? "var(--color-foreground)" : "var(--color-muted)"}>
                {dayName(d.date, "2-digit")}
              </text>
              {i === series.length - 1 && (
                <text x={middle} y={HEIGHT - 5} textAnchor="middle" fontSize="10" fill="var(--color-muted)">bugün</text>
              )}
            </g>
          );
        })}
      </svg>
    </div>
  );
}

function Categories({ lines, planned }: { lines: SellLine[]; planned: boolean }) {
  const rows = useMemo(() => {
    const sums = new Map<keyof typeof KINDS, number>();
    for (const line of lines) sums.set(line.kind, (sums.get(line.kind) ?? 0) + lineValue(line));
    const all = [...sums.values()].reduce((a, b) => a + b, 0);
    return [...sums]
      .sort((a, b) => b[1] - a[1])
      .map(([kind, platinum]) => ({ kind, platinum, share: all ? (platinum / all) * 100 : 0 }));
  }, [lines]);

  if (rows.length === 0) return <Empty>{planned ? "Planda satılacak eşya yok." : "Plan hazır olunca dağılım burada görünür."}</Empty>;
  return (
    <ul className="flex flex-col gap-2">
      {rows.map(r => (
        <li key={r.kind} className="text-12">
          <div className="flex justify-between gap-2">
            <span className="font-semibold">{KINDS[r.kind]}</span>
            <span className="tabular-nums text-muted"><span className="text-price-platinum">{r.platinum}p</span> · %{Math.round(r.share)}</span>
          </div>
          <div className="mt-1 h-1.5 overflow-hidden rounded-3 bg-white/6">
            <div className="h-full rounded-r-3 bg-void-teal" style={{ width: `${r.share}%` }} />
          </div>
        </li>
      ))}
    </ul>
  );
}

const MEDALS = ["text-rarity-gold", "text-rarity-silver", "text-rarity-bronze"];

function Leaders({ items }: { items: TopSoldItem[] }) {
  if (items.length === 0) return <Empty>İlk satışından sonra burada görünür.</Empty>;
  const most = Math.max(1, ...items.map(i => i.platinum));
  return (
    <ol className="flex flex-col gap-2">
      {items.map((item, i) => (
        <li key={item.name} className="flex items-center gap-2 text-12">
          <span className={`flex size-6 shrink-0 items-center justify-center rounded-full border border-current text-11 font-bold ${MEDALS[i] ?? "text-muted"}`}>
            {i + 1}
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex justify-between gap-2">
              <span className="truncate font-semibold" title={item.name}>{item.name} <span className="font-normal text-muted">×{item.count}</span></span>
              <span className="shrink-0 tabular-nums text-price-platinum">{item.platinum}p</span>
            </div>
            <div className="mt-1 h-1 overflow-hidden rounded-3 bg-white/6">
              <div className="h-full rounded-r-3 bg-orokin" style={{ width: `${(item.platinum / most) * 100}%` }} />
            </div>
          </div>
        </li>
      ))}
    </ol>
  );
}

/** `YYYY-MM-DD`, for file names. */
const today = () => new Date().toISOString().slice(0, 10);

function TradeSummary({ summary: s }: { summary: SalesSummary }) {
  const average = (platinum: number, count: number) => (count ? `${Math.round((platinum / count) * 10) / 10}p` : "–");
  return (
    <p className="text-12 text-muted tabular-nums">
      Satış başı ortalama <strong className="text-price-platinum">{average(s.soldPlat, s.soldCount)}</strong>
      {" "}· Brüt satış <strong className="text-price-platinum">{s.soldPlat}p</strong> ({s.soldCount} takas)
      {" "}· Alış <strong className="text-danger">{s.boughtPlat}p</strong> ({s.boughtCount} takas)
    </p>
  );
}

function AnalyticsView({ plan, salesSummary: s }: { plan: Plan | null; salesSummary: SalesSummary }) {
  const lines = useMemo(() => planLines(plan), [plan]);
  const [exportError, setExportError] = useState<string | null>(null);
  const exportSales = () => {
    setExportError(null);
    invoke<Sale[]>("seller_all_sales")
      .then(sales => downloadCsv(`frameforge-takaslar-${today()}.csv`, salesToCsv(sales)))
      .catch(e => setExportError(String(e)));
  };
  const portfolio = useMemo(() => ({
    platinum: totalValue(lines),
    ducats: plan?.ducats.reduce((sum, d) => sum + d.ducats * d.quantity, 0) ?? 0,
  }), [plan, lines]);

  return (
    <div className="flex h-full flex-col gap-3 overflow-y-auto p-3">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
        <TradeSummary summary={s} />
        <div className="flex flex-wrap gap-2">
          <button type="button" className={BTN} disabled={s.totalCount === 0} onClick={exportSales}>Takasları CSV indir</button>
          <button type="button" className={BTN} disabled={lines.length === 0}
            onClick={() => plan && downloadCsv(`frameforge-plan-${today()}.csv`, planToCsv(plan))}>
            Planı CSV indir
          </button>
        </div>
        {exportError && <p className="w-full text-12 text-danger" role="alert">{exportError}</p>}
      </div>

      <div className="grid shrink-0 grid-cols-2 gap-3 lg:grid-cols-4">
        <Kpi label="Bugün" value={signed(s.todayPlat)} tone={tone(s.todayPlat)} note={`${s.todayCount} takas`} title="UTC gününe göre" />
        <Kpi label="Son 7 gün" value={signed(s.weekPlat)} tone={tone(s.weekPlat)} note={`${s.weekCount} takas`} title="Bugün ve önceki 6 gün (UTC)" />
        <Kpi label="Toplam net kazanç" value={signed(s.totalPlat)} tone={tone(s.totalPlat)} note={`${s.totalCount} takas`} title="Kayıtlı son 1000 takas" />
        <Kpi label="Aktif portföy" value={plan ? `${portfolio.platinum}p` : "–"} tone="text-orokin-bright"
          note={plan ? <><span className="text-ducat">{portfolio.ducats}</span> Baro dukatı</> : "Plan bekleniyor"}
          title="Satılacak ve sıradaki eşyaların toplamı" />
      </div>

      <Panel title="14 Günlük Platin" hint="Günlük net (alımlar düşülür), UTC günü" className="shrink-0">
        <DailyChart series={s.dailySeries} />
        {s.dailySeries.every(d => d.count === 0) && <Empty>Son 14 günde takas yok.</Empty>}
        <details className="mt-1 text-11 text-muted">
          <summary className="cursor-pointer hover:text-foreground">Tablo olarak göster</summary>
          <table className="mt-1 w-full max-w-90 tabular-nums">
            <thead><tr className="text-left"><th>Gün</th><th className="text-right">Platin</th><th className="text-right">Takas</th></tr></thead>
            <tbody>
              {s.dailySeries.map(d => (
                <tr key={d.date}><td>{dayName(d.date, "long")}</td><td className="text-right">{signed(d.platinum)}</td><td className="text-right">{d.count}</td></tr>
              ))}
            </tbody>
          </table>
        </details>
      </Panel>

      <div className="grid shrink-0 gap-3 md:grid-cols-2">
        <Panel title="Portföy Dağılımı" hint="Satılacak + sırada, platine göre"><Categories lines={lines} planned={plan !== null} /></Panel>
        <Panel title="En Çok Kazandıran 5 Eşya" hint="Kayıtlı takaslar"><Leaders items={s.topItems} /></Panel>
      </div>
    </div>
  );
}

export default memo(AnalyticsView);
