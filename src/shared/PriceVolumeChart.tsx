// Daily prices over daily volume, in plain SVG. The SVG is stretched to the width
// of its box, so everything that must keep its shape (text, dots) is HTML on top.
import { memo, useId, useMemo, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import {
  computeChartStats, dayPositions, nearestIndex, priceDomain, spreadLabels, type ChartPoint, type ChartStats,
} from "./chartMath";

const W = 1000;
const LABEL_GAP = 12;

const PRICE = "var(--color-orokin)";
const SMA = "var(--color-void-teal)";
const SUPPORT = "var(--color-success)";
const RESISTANCE = "var(--color-danger)";
// Apart from the four above: a live price must not look like a support line.
const LIVE_SELL = "var(--color-price-platinum)";
const LIVE_BUY = "var(--color-info)";

const plat = (n: number) => `${n.toLocaleString("en-US", { maximumFractionDigits: 1 })}p`;
const amount = (n: number) => n.toLocaleString("en-US", { maximumFractionDigits: 0 });
const percent = (n: number) => `${n > 0 ? "+" : n < 0 ? "−" : ""}${Math.abs(n).toLocaleString("en-US", { maximumFractionDigits: 1 })}%`;
const dayFormat = new Intl.DateTimeFormat("en-US", { day: "numeric", month: "short", timeZone: "UTC" });
function day(date: string): string {
  const time = Date.parse(`${date}T00:00:00Z`);
  return Number.isFinite(time) ? dayFormat.format(time) : date;
}

type Level = { name: string; price: number; color: string; dash?: string; y: number; edge: string };

type Geometry = {
  stats: ChartStats;
  positions: number[];
  /** Height of each price, in pixels from the top. */
  ys: number[];
  line: string;
  area: string;
  sma: string;
  bars: { x: number; y: number; width: number; height: number; color: string }[];
  levels: Level[];
  labels: number[];
};

function layout(points: ChartPoint[], height: number, liveSell?: number | null, liveBuy?: number | null): Geometry {
  const stats = computeChartStats(points);
  const { positions, dayWidth } = dayPositions(points.map(p => p.date));
  const live = [liveSell, liveBuy].filter((n): n is number => n != null && n > 0);
  const { low, high } = priceDomain(stats.min, stats.max, live);
  const priceHeight = height * 0.72;
  const volumeHeight = height * 0.24;
  const y = (price: number) => priceHeight * (1 - (price - low) / (high - low));
  const xy = (i: number, price: number) => `${(positions[i] * W).toFixed(1)},${y(price).toFixed(1)}`;

  const line = points.map((p, i) => xy(i, p.price)).join(" ");
  const width = Math.min(dayWidth * 0.7, 0.035) * W;
  const level = (name: string, price: number, color: string, dash?: string): Level => ({
    name, price, color, dash,
    // A live price off the axis is drawn at its edge and marked with an arrow.
    y: Math.min(Math.max(y(price), 1), priceHeight - 1),
    edge: price > high ? "▲ " : price < low ? "▼ " : "",
  });
  const levels = [level("Resistance", stats.resistance, RESISTANCE, "6 4"), level("Support", stats.support, SUPPORT, "6 4")];
  if (liveSell != null && liveSell > 0) levels.push(level("Seller", liveSell, LIVE_SELL));
  if (liveBuy != null && liveBuy > 0) levels.push(level("Buyer", liveBuy, LIVE_BUY));

  return {
    stats, positions, line, levels,
    ys: points.map(p => y(p.price)),
    area: `${(positions[0] * W).toFixed(1)},${priceHeight} ${line} ${(positions[points.length - 1] * W).toFixed(1)},${priceHeight}`,
    sma: stats.sma.flatMap((v, i) => (v == null ? [] : [xy(i, v)])).join(" "),
    bars: points.map((p, i) => {
      const barHeight = stats.maxVolume > 0 ? Math.max((p.volume / stats.maxVolume) * volumeHeight, p.volume > 0 ? 1 : 0) : 0;
      const change = i > 0 ? p.price - points[i - 1].price : 0;
      return {
        x: positions[i] * W - width / 2, y: height - barHeight, width, height: barHeight,
        color: change > 0 ? SUPPORT : change < 0 ? RESISTANCE : "var(--color-muted)",
      };
    }),
    labels: spreadLabels(levels.map(l => l.y), LABEL_GAP, height),
  };
}

/** Everything that does not follow the pointer. */
const Plot = memo(function Plot({ geometry, height, label }: { geometry: Geometry; height: number; label: string }) {
  const gradient = useId().replace(/\W/g, "");
  return (
    <svg viewBox={`0 0 ${W} ${height}`} preserveAspectRatio="none" className="absolute inset-0 size-full" role="img" aria-label={label}>
      <defs>
        <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={PRICE} stopOpacity="0.3" />
          <stop offset="100%" stopColor={PRICE} stopOpacity="0" />
        </linearGradient>
      </defs>
      <line x1="0" x2={W} y1={height - 0.5} y2={height - 0.5} stroke="var(--color-border)" vectorEffect="non-scaling-stroke" />
      {geometry.bars.map((b, i) => (
        <rect key={i} x={b.x} y={b.y} width={b.width} height={b.height} fill={b.color} fillOpacity="0.65" />
      ))}
      <polygon points={geometry.area} fill={`url(#${gradient})`} />
      {geometry.levels.map(l => (
        <line key={l.name} x1="0" x2={W} y1={l.y} y2={l.y} stroke={l.color} strokeOpacity="0.75" strokeDasharray={l.dash}
          vectorEffect="non-scaling-stroke" />
      ))}
      <polyline points={geometry.sma} fill="none" stroke={SMA} strokeWidth="1.5" strokeDasharray="4 3" vectorEffect="non-scaling-stroke" />
      <polyline points={geometry.line} fill="none" stroke={PRICE} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round"
        vectorEffect="non-scaling-stroke" />
    </svg>
  );
});

function Figure({ name, children, color, dashed, title }: {
  name: string; children: ReactNode; color?: string; dashed?: boolean; title?: string;
}) {
  return (
    <span className="whitespace-nowrap" title={title}>
      {color && <span aria-hidden className={`mr-1 inline-block w-3 border-t-2 align-middle ${dashed ? "border-dashed" : ""}`} style={{ borderColor: color }} />}
      <span className="text-muted">{name}</span> <b className="font-semibold text-foreground">{children}</b>
    </span>
  );
}

type Props = {
  /** Oldest first, one per day. */
  points: ChartPoint[];
  /** Pixels of the plot, without the figures above and the dates below. */
  height?: number;
  liveSell?: number | null;
  liveBuy?: number | null;
  /** What the chart shows, for screen readers. */
  label: string;
  /** Sits at the right end of the figures. */
  toolbar?: ReactNode;
};

function PriceVolumeChart({ points, height = 160, liveSell, liveBuy, label, toolbar }: Props) {
  const [hovered, setHovered] = useState<number | null>(null);
  const geometry = useMemo(
    () => (points.length < 2 ? null : layout(points, height, liveSell, liveBuy)), [points, height, liveSell, liveBuy]);

  if (!geometry) {
    return (
      <div className="flex flex-wrap items-center justify-between gap-2 py-1 text-11 text-muted">
        <span>Not enough sales in this period for a chart.</span>
        {toolbar}
      </div>
    );
  }

  const { stats, positions } = geometry;
  // A shorter period may have left the hovered day behind.
  const index = hovered != null && hovered < points.length ? hovered : null;
  const focus = index == null ? null : points[index];
  const sma = stats.sma[index ?? points.length - 1];
  const smaFigure = (
    <Figure name={`SMA${stats.maWindow}`} color={SMA} dashed title={`Average of the last ${stats.maWindow} days with sales`}>
      {sma == null ? "—" : plat(sma)}
    </Figure>
  );

  const onPointer = (e: PointerEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    if (box.width > 0) setHovered(nearestIndex(positions, (e.clientX - box.left) / box.width));
  };
  const onKey = (e: KeyboardEvent) => {
    const step = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
    if (!step) return;
    e.preventDefault();
    setHovered(index == null ? points.length - 1 : Math.min(Math.max(index + step, 0), points.length - 1));
  };

  return (
    <div className="text-11 tabular-nums">
      <div className="mb-1 flex min-h-6 flex-wrap items-center justify-between gap-x-3 gap-y-1">
        <div className="flex flex-wrap gap-x-3">
          {focus ? (
            <>
              <Figure name="Date">{day(focus.date)}</Figure>
              <Figure name="Median" color={PRICE}>{plat(focus.price)}</Figure>
              {smaFigure}
              <Figure name="Volume">{amount(focus.volume)}</Figure>
            </>
          ) : (
            <>
              <Figure name="Low">{plat(stats.min)}</Figure>
              <Figure name="High">{plat(stats.max)}</Figure>
              {smaFigure}
              <Figure name="Current" color={PRICE} title="Median of the period's last day with sales">{plat(stats.last)}</Figure>
              <Figure name="Change" title="Since the first day of the period">{percent(stats.changePct)}</Figure>
            </>
          )}
        </div>
        {toolbar}
      </div>

      <div className="flex gap-1.5">
        <div className="relative min-w-0 flex-1 cursor-crosshair rounded-3 outline-none focus-visible:ring-1 focus-visible:ring-orokin/60"
          style={{ height }} tabIndex={0} role="group" aria-label="Move between days with the left and right arrow keys"
          onPointerMove={onPointer} onPointerDown={onPointer} onPointerLeave={() => setHovered(null)}
          onKeyDown={onKey} onBlur={() => setHovered(null)}>
          <Plot geometry={geometry} height={height}
            label={`${label}: low ${plat(stats.min)}, high ${plat(stats.max)}, current ${plat(stats.last)}, change ${percent(stats.changePct)}, support ${plat(stats.support)}, resistance ${plat(stats.resistance)}`} />
          {index != null && (
            <div className="pointer-events-none absolute inset-y-0 w-0" style={{ left: `${positions[index] * 100}%` }}>
              <div className="absolute inset-y-0 border-l border-dashed border-muted/70" />
              <div className="absolute size-2 -translate-1/2 rounded-full bg-orokin ring-2 ring-surface" style={{ top: geometry.ys[index] }} />
            </div>
          )}
        </div>
        <div className="relative w-27 shrink-0 text-10" style={{ height }}>
          {geometry.levels.map((l, i) => (
            <span key={l.name} className="absolute left-0 flex -translate-y-1/2 items-center gap-1 whitespace-nowrap leading-none"
              style={{ top: geometry.labels[i] }}>
              <span aria-hidden className={`w-2 border-t-2 ${l.dash ? "border-dashed" : ""}`} style={{ borderColor: l.color }} />
              <span className="text-muted">{l.name}</span>
              <span className="text-foreground">{l.edge}{plat(l.price)}</span>
            </span>
          ))}
        </div>
      </div>
      <div className="mr-28.5 mt-0.5 flex justify-between text-10 text-muted">
        <span>{day(points[0].date)}</span>
        <span>{day(points[points.length - 1].date)}</span>
      </div>
      <span className="sr-only" role="status">
        {focus && `${day(focus.date)}: ${plat(focus.price)}, volume ${amount(focus.volume)}`}
      </span>
    </div>
  );
}

export default memo(PriceVolumeChart);
