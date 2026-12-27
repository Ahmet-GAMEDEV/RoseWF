// The ninth template of the market guide: what standing buys, and what ducats buy.
import { memo, useMemo, useState } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useWindowActive } from "../shared/useWindowActive";
import { formatCompact, formatPlat } from "./helpers";
import {
  DUCAT_BANDS, filterBaroItems, filterDucanator, filterSyndicateOffers, formatCountdown, parseSyndicates,
  summarizeDucanator, summarizeSyndicateOffers, SYNDICATES,
  type DucanatorFilter, type DucanatorSort, type SyndicateFilter, type SyndicateSort,
} from "./syndicateHelpers";
import { LAZY, Search, Select } from "./templates";
import type {
  BaroItemRow, BaroReport, BaroVerdict, DucanatorRow, LiquidityTier, MarketIntelReport, SyndicateKind, SyndicateOfferRow,
} from "./types";

type Inspect = (item: InspectedItem) => void;
type Props = { report: MarketIntelReport; onInspect: Inspect };

const PAGE = 50;
const STORAGE_KEY = "ff_my_syndicates";

const ROW = "grid items-center gap-x-2 px-2";
const OFFER_COLUMNS = `${ROW} grid-cols-[minmax(12rem,1.8fr)_8rem_minmax(10rem,1.4fr)_repeat(3,minmax(5rem,1fr))_8rem]`;
const BARO_COLUMNS = `${ROW} grid-cols-[minmax(12rem,2fr)_repeat(6,minmax(4.5rem,1fr))_9rem]`;
const DUCAT_COLUMNS = `${ROW} grid-cols-[minmax(12rem,2fr)_repeat(5,minmax(5rem,1fr))]`;

const KINDS: Record<SyndicateKind, string> = {
  augment: "Warframe Augment",
  weaponAugment: "Silah Augment",
  weapon: "Sendika Silahı",
  archwingPart: "Archwing Parçası",
  special: "Özel",
};

const LIQUIDITY: Record<LiquidityTier, [string, string]> = {
  high: ["Yüksek", "text-void-teal"],
  medium: ["Orta", "text-info"],
  low: ["Düşük", "text-warning"],
};

const VERDICTS: Record<BaroVerdict, [string, string, string]> = {
  buyProfit: ["Al — Kârlı", "text-success", "Medyan fiyatı, dukatlarının platin karşılığının üstünde"],
  buyFair: ["Başa Baş", "text-info", "Medyan fiyatı, dukatlarının platin karşılığına yakın"],
  skip: ["Geç", "text-warning", "Satmak için almaya değmez"],
  untradable: ["Takas Edilemez", "text-muted", "Yalnızca kendin kullanabilirsin"],
};

const SYNDICATE_NAMES = new Map(SYNDICATES.map(s => [s.id, s.label]));
const syndicateNames = (row: SyndicateOfferRow) => row.syndicates.map(id => SYNDICATE_NAMES.get(id) ?? id).join(", ");

const decimal = (n: number) => n.toLocaleString("tr-TR", { maximumFractionDigits: 1 });
const plat = (n: number | null) => (n == null ? "—" : `${decimal(n)}p`);

const OwnedBadge = ({ count }: { count: number }) =>
  count > 0 ? <span className="orokin-badge text-owned" title="Envanterindeki adet">Elinde ×{count}</span> : null;

function Check({ checked, disabled, onChange, children }: {
  checked: boolean; disabled?: boolean; onChange: (v: boolean) => void; children: string;
}) {
  return (
    <label className="flex items-center gap-1 text-12">
      <input type="checkbox" checked={checked} disabled={disabled} onChange={e => onChange(e.target.checked)} />
      {children}
    </label>
  );
}

function More({ total, limit, onLimit }: { total: number; limit: number; onLimit: (n: number) => void }) {
  if (total <= limit) return null;
  return (
    <div className="mt-2 flex justify-center gap-2">
      <button className={BTN} onClick={() => onLimit(limit + PAGE)}>Daha fazla göster (+{PAGE})</button>
      <button className={BTN} onClick={() => onLimit(total)}>Tümü ({total})</button>
    </div>
  );
}

// ─── 1. Syndicate standing ────────────────────────────────────────────────────

function loadSyndicates(): string[] {
  try { return parseSyndicates(localStorage.getItem(STORAGE_KEY)); } catch { return []; }
}

const OfferRow = memo(function OfferRow({ row, onInspect }: { row: SyndicateOfferRow; onInspect: Inspect }) {
  const [pace, tone] = LIQUIDITY[row.liquidity] ?? LIQUIDITY.low;
  // The figures are of the unranked mod; let the order book open there as well.
  const rank = row.kind === "augment" || row.kind === "weaponAugment" ? 0 : null;
  const inStock = row.syndicates.includes("kahl");
  return (
    <div role="row" className={`${OFFER_COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5 ${LAZY}`}>
      <span role="cell">
        <ItemName item={{ slug: row.slug, name: row.name, rank }} onInspect={onInspect} />
        {row.warframe && <span className="block text-10 text-muted">{row.warframe}</span>}
      </span>
      <span role="cell" className="text-11 text-muted">{KINDS[row.kind] ?? row.kind}</span>
      <span role="cell" className="text-11">{syndicateNames(row)}</span>
      <span role="cell" className="text-right font-bold text-price-platinum">{plat(row.median)}</span>
      <span role="cell" className="text-right">{row.standing_cost.toLocaleString("tr-TR")}{inStock && " Stock"}</span>
      <span role="cell" className={`text-right ${inStock ? "text-muted" : "font-semibold text-orokin"}`}
        title={inStock ? "Standing ile değil, Kahl'ın Stock'u ile alınır" : undefined}>
        {plat(inStock ? null : row.plat_per_25k)}
      </span>
      <span role="cell" className="text-right">
        <span className={`orokin-badge whitespace-nowrap ${tone}`}>{pace} · {decimal(row.daily_volume)}/gün</span>
      </span>
    </div>
  );
});

function SyndicateOffers({ report, onInspect }: Props) {
  const rows = report.syndicate_offers;
  const [filter, setFilter] = useState<SyndicateFilter>(
    () => ({ query: "", syndicates: loadSyndicates(), kind: "all", liquidity: "all", sortBy: "price" }));
  const [limit, setLimit] = useState(PAGE);
  const mine = filter.syndicates;

  const shown = useMemo(() => filterSyndicateOffers(rows, filter), [rows, filter]);
  const { priciest, efficient, fastest } = useMemo(() => summarizeSyndicateOffers(rows, mine), [rows, mine]);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<SyndicateFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };
  const choose = (syndicates: string[]) => {
    change({ syndicates });
    // Without storage the choice lasts until the view is closed.
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(syndicates)); } catch { /* see above */ }
  };

  return (
    <Panel title="Sendika Standing — En Pahalılar" hint={`${shown.length} eşya · standing'ini platine çevir`}>
      <div className="mb-2 flex flex-wrap items-center gap-1.5" role="group" aria-label="Bağlı Sendikalarım">
        <span className="orokin-eyebrow mr-1">Bağlı Sendikalarım</span>
        {SYNDICATES.map(s => {
          const on = mine.includes(s.id);
          return (
            <button key={s.id} aria-pressed={on} onClick={() => choose(on ? mine.filter(id => id !== s.id) : [...mine, s.id])}
              className={`cursor-pointer rounded-full border px-2.5 py-0.5 text-11 font-semibold transition-colors ${on
                ? "border-orokin/70 bg-orokin/18 text-orokin-bright"
                : `${s.group === "extra" ? "border-dashed" : ""} border-border text-muted hover:text-foreground`}`}>
              {s.label}
            </button>
          );
        })}
        {mine.length > 0
          ? <button className={BTN} onClick={() => choose([])}>Temizle</button>
          : <span className="text-11 text-muted">Seçim yok: tüm sendikalar gösteriliyor.</span>}
      </div>

      <div className="mb-2 grid grid-cols-1 gap-2 min-[980px]:grid-cols-3">
        <Kpi label="En Pahalı Sendika Eşyası" value={priciest?.name ?? "—"} tone="text-orokin-bright"
          note={priciest ? `${plat(priciest.median)} · ${syndicateNames(priciest)}` : "eşya yok"}
          title="Seçili sendikaların medyan fiyatı en yüksek eşyası" />
        <Kpi label="En Verimli (Plat / 25k Standing)" value={efficient?.name ?? "—"} tone="text-void-teal"
          note={efficient ? `${plat(efficient.plat_per_25k)} / 25k · likidite ${LIQUIDITY[efficient.liquidity]?.[0] ?? "—"}` : "standing ile alınan eşya yok"}
          title="Harcanan standing başına en çok platin; düzenli satılanlar önceliklidir" />
        <Kpi label="En Hızlı Satan Likit Eşya" value={fastest?.name ?? "—"} tone="text-info"
          note={fastest ? `${decimal(fastest.daily_volume)}/gün · ${plat(fastest.median)}` : "eşya yok"}
          title="Günlük satış adedi en yüksek eşya" />
      </div>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select<SyndicateFilter["kind"]> value={filter.kind} onChange={kind => change({ kind })} label="Tür"
          options={[["all", "Tüm türler"], ...(Object.entries(KINDS) as [SyndicateKind, string][])]} />
        <Select value={filter.liquidity} onChange={liquidity => change({ liquidity })} label="Likidite"
          options={[["all", "Tüm likidite"], ["high", "Yüksek"], ["mediumPlus", "Orta+"]]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Mod veya Warframe ara…" />
        <Select<SyndicateSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sıralama" options={[
          ["price", "En Pahalı (Fiyat)"], ["platPer25k", "Plat / 25k Standing"], ["score", "Kâr × Hacim"], ["volume", "Günlük Hacim"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "Fiyatlanabilen sendika eşyası yok; Yenile ile tekrar deneyin." : "Eşleşen sendika eşyası yok."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Sendika eşyaları" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${OFFER_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Eşya</span>
              <span role="columnheader">Tür</span>
              <span role="columnheader">Sendika</span>
              <span role="columnheader" className="text-right">Medyan</span>
              <span role="columnheader" className="text-right">Standing</span>
              <span role="columnheader" className="text-right" title="Harcanan her 25.000 standing'in platin karşılığı">Plat / 25k</span>
              <span role="columnheader" className="text-right" title="Günlük ortalama satış">Likidite</span>
            </div>
            {shown.slice(0, limit).map(row => <OfferRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <More total={shown.length} limit={limit} onLimit={setLimit} />
    </Panel>
  );
}

// ─── 2. Baro Ki'Teer & ducanator ──────────────────────────────────────────────

const BaroRow = memo(function BaroRow({ row, onInspect }: { row: BaroItemRow; onInspect: Inspect }) {
  const [label, tone, reason] = VERDICTS[row.verdict] ?? VERDICTS.skip;
  const profit = row.net_profit;
  return (
    <div role="row" className={`${BARO_COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5 ${LAZY}`}>
      <span role="cell">
        {row.slug ? <ItemName item={{ slug: row.slug, name: row.name }} onInspect={onInspect} /> : <span className="font-semibold">{row.name}</span>}
      </span>
      <span role="cell" className="text-right font-semibold text-ducat">{row.ducats.toLocaleString("tr-TR")}</span>
      <span role="cell" className="text-right text-muted">{formatCompact(row.credits)}</span>
      <span role="cell" className="text-right text-price-platinum" title={`Günlük satış: ${decimal(row.daily_volume)}`}>{plat(row.median_price)}</span>
      <span role="cell" className="text-right">{plat(row.plat_per_100_ducats)}</span>
      <span role="cell" title={row.implied_plat_cost == null ? undefined : `Dukatların platin karşılığı: ${plat(row.implied_plat_cost)}`}
        className={`text-right font-bold ${profit == null || profit === 0 ? "text-muted" : profit > 0 ? "text-success" : "text-danger"}`}>
        {profit != null && profit > 0 && "+"}{plat(profit)}
      </span>
      <span role="cell" className="text-right">{row.owned > 0 ? <OwnedBadge count={row.owned} /> : <span className="text-muted">—</span>}</span>
      <span role="cell"><span className={`orokin-badge whitespace-nowrap ${tone}`} title={reason}>{label}</span></span>
    </div>
  );
});

const localTime = (iso: string | null) =>
  iso && Number.isFinite(Date.parse(iso)) ? new Date(iso).toLocaleString("tr-TR", { dateStyle: "medium", timeStyle: "short" }) : undefined;

/** The report is a snapshot; the clock may since have passed Baro's arrival or departure. */
function BaroStatus({ baro, visible }: { baro: BaroReport; visible: boolean }) {
  const active = useWindowActive() && visible;
  const [now, setNow] = useState(Date.now);
  useActiveInterval(() => setNow(Date.now()), 30_000, active);
  const next = baro.active ? baro.expiry : baro.activation;
  const outdated = next != null && Date.parse(next) <= now;
  const place = baro.location || "konum bilinmiyor";
  return (
    <div className={`rounded-6 border px-3 py-2 text-13 ${baro.active && !outdated ? "border-success/40 bg-success/10" : "border-border bg-white/3"}`}>
      <b>{outdated ? (baro.active ? "⏳ Baro Ayrıldı" : "🟢 Baro Gelmiş Olmalı") : baro.active ? "🟢 Baro Geldi" : "⏳ Baro Yolda"}</b>
      {" · "}{place}{" · "}
      {outdated ? "güncel durum için Yenile'ye basın" : (
        <span title={localTime(next)}>
          {baro.active ? "Kalan" : "Gelişine"}: <b className="text-orokin-bright tabular-nums">{formatCountdown(next, now)}</b>
        </span>
      )}
    </div>
  );
}

function Baro({ baro, onInspect, visible }: { baro: BaroReport | null; onInspect: Inspect; visible: boolean }) {
  const [onlyTradable, setOnlyTradable] = useState(false);
  const [onlyMissing, setOnlyMissing] = useState(false);
  const shown = useMemo(() => filterBaroItems(baro?.items ?? [], onlyTradable, onlyMissing), [baro, onlyTradable, onlyMissing]);

  return (
    <Panel title="Baro Ki'Teer" hint={baro?.active ? `${shown.length} eşya · dukatın karşılığını veriyor mu?` : undefined}>
      {!baro ? <Empty>Baro bilgisi alınamadı; Yenile ile tekrar deneyin.</Empty> : <BaroStatus baro={baro} visible={visible} />}
      {baro?.active && (
        <>
          <div className="my-2 flex flex-wrap items-center gap-3">
            <Check checked={onlyTradable} onChange={setOnlyTradable}>Sadece Takas Edilebilir</Check>
            <Check checked={onlyMissing} onChange={setOnlyMissing}>Sadece Elimde Olmayanlar</Check>
            {baro.implied_ducats_per_plat != null && (
              <span className="ml-auto text-11 text-muted" title="Net kâr, dukatların bu kurla platine çevrilmiş maliyetine göre hesaplanır">
                Kur: 1p ≈ {decimal(baro.implied_ducats_per_plat)} dukat
              </span>
            )}
          </div>
          {shown.length === 0 ? (
            <Empty>{baro.items.length === 0 ? "Baro'nun envanteri henüz alınamadı; Yenile ile tekrar deneyin." : "Eşleşen Baro eşyası yok."}</Empty>
          ) : (
            <div className="overflow-x-auto">
              <div role="table" aria-label="Baro envanteri" className="min-w-220 text-12 tabular-nums">
                <div role="row" className={`${BARO_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
                  <span role="columnheader">Eşya</span>
                  <span role="columnheader" className="text-right">Dukat</span>
                  <span role="columnheader" className="text-right">Kredi</span>
                  <span role="columnheader" className="text-right">Medyan</span>
                  <span role="columnheader" className="text-right" title="Harcanan her 100 dukatın platin karşılığı">p/100d</span>
                  <span role="columnheader" className="text-right" title="Medyan − dukatların platin karşılığı">Net Kâr</span>
                  <span role="columnheader" className="text-right">Elinde</span>
                  <span role="columnheader">Karar</span>
                </div>
                {shown.map(row => <BaroRow key={row.name} row={row} onInspect={onInspect} />)}
              </div>
            </div>
          )}
        </>
      )}
    </Panel>
  );
}

const DucatRow = memo(function DucatRow({ row, onInspect }: { row: DucanatorRow; onInspect: Inspect }) {
  return (
    <div role="row" className={`${DUCAT_COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5 ${LAZY}`}>
      <span role="cell" className="flex flex-wrap items-center gap-1">
        <ItemName item={{ slug: row.slug, name: row.name }} onInspect={onInspect} />
        <OwnedBadge count={row.owned} />
      </span>
      <span role="cell" className="text-right font-semibold text-ducat">{row.ducats}</span>
      <span role="cell" className="text-right text-price-platinum">{plat(row.median)}</span>
      <span role="cell" className="text-right font-bold text-orokin-bright">{decimal(row.ducats_per_plat)}</span>
      <span role="cell" className="text-right">{plat(row.plat_per_100_ducats)}</span>
      <span role="cell" className="text-right">{decimal(row.daily_volume)}</span>
    </div>
  );
});

function Ducanator({ rows, onInspect }: { rows: DucanatorRow[]; onInspect: Inspect }) {
  const [filter, setFilter] = useState<DucanatorFilter>({ query: "", ducats: null, onlyOwned: false, sortBy: "ducatsPerPlat" });
  const [limit, setLimit] = useState(PAGE);
  const { best, liquid, ownedRows } = useMemo(() => summarizeDucanator(rows), [rows]);
  // A refresh may leave nothing owned, and the disabled box could not be unticked.
  const onlyOwned = filter.onlyOwned && ownedRows > 0;
  const shown = useMemo(() => filterDucanator(rows, { ...filter, onlyOwned }), [rows, filter, onlyOwned]);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<DucanatorFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };

  return (
    <Panel title="Ducanator" hint={`${shown.length} Prime parça · platin başına en çok dukat`}>
      <div className="mb-2 grid grid-cols-1 gap-2 min-[980px]:grid-cols-3">
        <Kpi label="En İyi Dukat / Plat" value={best ? `${decimal(best.ducats_per_plat)} dukat` : "—"} tone="text-ducat"
          note={best?.name ?? "parça yok"} title="1 platinle alınan dukat; düzenli satılan parçalar önceliklidir" />
        <Kpi label="100 Dukat Maliyeti" value={plat(best?.plat_per_100_ducats ?? null)} tone="text-price-platinum"
          note={best ? `${formatPlat(best.median)} / ${best.ducats} dukatlık parçayla` : "parça yok"} title="En iyi parçayla 100 dukat toplamanın platin karşılığı" />
        <Kpi label="Likit Parça Sayısı" value={formatCompact(liquid)} tone="text-void-teal" note={`${rows.length} parça içinde`}
          title="Günde en az 1,5 adet satılan parçalar" />
      </div>
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select value={filter.ducats == null ? "" : String(filter.ducats)} label="Dukat bandı"
          onChange={band => change({ ducats: band ? Number(band) : null })}
          options={[["", "Tüm dukatlar"], ...DUCAT_BANDS.map((d): [string, string] => [String(d), `${d}d`])]} />
        <Check checked={onlyOwned} disabled={ownedRows === 0} onChange={value => change({ onlyOwned: value })}>Sadece Elimde Olanlar</Check>
        <Search value={filter.query} onChange={query => change({ query })} label="Prime parça ara…" />
        <Select<DucanatorSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sıralama" options={[
          ["ducatsPerPlat", "Dukat / Plat"], ["volume", "Günlük Hacim"], ["price", "Fiyat"], ["ducats", "Dukat"],
        ]} />
      </div>
      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "Dukat verisi yok; Yenile ile tekrar deneyin." : "Eşleşen parça yok."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Ducanator" className="min-w-180 text-12 tabular-nums">
            <div role="row" className={`${DUCAT_COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
              <span role="columnheader">Prime Parça</span>
              <span role="columnheader" className="text-right">Dukat</span>
              <span role="columnheader" className="text-right">Medyan</span>
              <span role="columnheader" className="text-right">Dukat / Plat</span>
              <span role="columnheader" className="text-right" title="Bu parçayla 100 dukat toplamanın maliyeti">p/100d</span>
              <span role="columnheader" className="text-right">Günlük Hacim</span>
            </div>
            {shown.slice(0, limit).map(row => <DucatRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <More total={shown.length} limit={limit} onLimit={setLimit} />
    </Panel>
  );
}

// ─── The template ─────────────────────────────────────────────────────────────

type SubView = "syndicates" | "baro";
const SUB_VIEWS: [SubView, string][] = [
  ["syndicates", "⚔️ Sendika Standing — En Pahalılar"],
  ["baro", "🏛️ Baro Ki'Teer & Ducanator"],
];

export function BaroSyndicate({ report, onInspect, visible = true }: Props & { visible?: boolean }) {
  const [view, setView] = useState<SubView>("syndicates");
  return (
    <div className="space-y-2">
      <nav className="flex flex-wrap gap-1" aria-label="Sendika ve Baro görünümleri">
        {SUB_VIEWS.map(([id, label]) => (
          <button key={id} onClick={() => setView(id)} aria-current={view === id ? "page" : undefined}
            className={`${BTN} font-semibold ${view === id ? "border-void-teal/70 text-void-teal" : ""}`}>
            {label}
          </button>
        ))}
      </nav>
      {view === "syndicates" ? <SyndicateOffers report={report} onInspect={onInspect} /> : (
        <>
          <Baro baro={report.baro} onInspect={onInspect} visible={visible} />
          <Ducanator rows={report.ducanator} onInspect={onInspect} />
        </>
      )}
    </div>
  );
}
