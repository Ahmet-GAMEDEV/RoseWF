// The tenth template of the market guide: what Endo and Vosfor are worth in platinum.
import { memo, useCallback, useMemo, useState, type ReactNode } from "react";
import { Empty, Kpi, Panel } from "../seller/cards";
import type { InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import {
  calcPackEv, filterArcaneArbitrage, filterModFlips, PACK_VOSFOR, sellsPackItem, summarizeArcanes, summarizeModFlips,
  summarizeVosforRoi, type ArcaneFilter, type ArcaneSort, type ModFlipFilter, type ModFlipSort, type PackEv,
} from "./endoHelpers";
import { formatChance, formatCompact, stillOffered } from "./helpers";
import { LAZY, Search, Segments, Select } from "./templates";
import type {
  ArcaneArbitrageRow, ArcanePackItem, ArcanePackRow, ArcaneVerdict, LiquidityTier, MarketIntelReport, ModFlipRow, ModRarity,
} from "./types";

type Inspect = (item: InspectedItem) => void;
type Props = { report: MarketIntelReport; onInspect: Inspect };
type Section = "mods" | "arcanes" | "packs";

const PAGE = 50;
const MOD_COLUMNS = "grid grid-cols-[minmax(11rem,1.8fr)_repeat(2,5.5rem)_repeat(4,minmax(5rem,1fr))_minmax(7.5rem,1fr)] items-center gap-x-2 px-2";
const ARCANE_COLUMNS = "grid grid-cols-[minmax(10rem,1.6fr)_7.5rem_repeat(2,6.5rem)_repeat(2,minmax(5rem,1fr))_minmax(6rem,1fr)_minmax(5rem,1fr)] items-center gap-x-2 px-2";
const PACK_COLUMNS = "grid grid-cols-[minmax(11rem,1.8fr)_repeat(6,minmax(5rem,1fr))_5.5rem] items-center gap-x-2 px-2";
const HEAD = "py-1.5 text-11 font-semibold text-muted";

const RARITIES: Record<ModRarity, [string, string]> = {
  Common: ["Yaygın", "text-rarity-bronze"],
  Uncommon: ["Sıradışı", "text-rarity-silver"],
  Rare: ["Nadir", "text-rarity-gold"],
  Legendary: ["Efsanevi", "text-foreground"],
};

const LIQUIDITY: Record<LiquidityTier, [string, string]> = {
  high: ["Yüksek", "text-void-teal"],
  medium: ["Orta", "text-info"],
  low: ["Düşük", "text-warning"],
};

const VERDICTS: Record<ArcaneVerdict, [string, string]> = {
  mergeSell: ["Birleştir & Sat", "text-void-teal"],
  sellR0: ["R0 Olarak Sat", "text-orokin"],
  fair: ["Dengeli", "text-muted"],
  partial: ["Eksik Fiyat", "text-inactive"],
};

const decimal = (n: number | null) => (n == null ? "—" : n.toLocaleString("tr-TR", { maximumFractionDigits: 1 }));
const fine = (n: number | null) => (n == null ? "—" : n.toLocaleString("tr-TR", { maximumFractionDigits: 2 }));
const plat = (n: number | null) => (n == null ? "—" : `${decimal(n)}p`);
const signed = (n: number | null) => (n == null ? "—" : `${n > 0 ? "+" : ""}${plat(n)}`);
const signedPct = (n: number) => `${n > 0 ? "+" : n < 0 ? "−" : ""}%${decimal(Math.abs(n))}`;
const gainTone = (n: number | null) => (n == null || n === 0 ? "text-muted" : n > 0 ? "text-success" : "text-danger");

/** The price of one rank; a click opens the live order book of exactly that rank. */
function RankPrice({ slug, name, rank, price, onInspect }: {
  slug: string; name: string; rank: number; price: number | null; onInspect: Inspect;
}) {
  return (
    <button type="button" className={`${BTN} whitespace-nowrap`} title={`${name} · R${rank} canlı emir defterini aç`}
      aria-label={`${name} R${rank} ${plat(price)}, canlı emir defterini aç`} onClick={() => onInspect({ slug, name, rank })}>
      <span className="text-10 text-muted">R{rank}</span> <b className="text-price-platinum">{plat(price)}</b>
    </button>
  );
}

function Pager({ total, limit, onChange }: { total: number; limit: number; onChange: (limit: number) => void }) {
  if (total <= limit) return null;
  return (
    <div className="mt-2 flex justify-center gap-2">
      <button className={BTN} onClick={() => onChange(limit + PAGE)}>Daha fazla göster (+{PAGE})</button>
      <button className={BTN} onClick={() => onChange(total)}>Tümü ({total})</button>
    </div>
  );
}

const Kpis = ({ children }: { children: ReactNode }) => (
  <div className="mb-2 grid grid-cols-1 gap-2 min-[760px]:grid-cols-3">{children}</div>
);

// ─── Mods ─────────────────────────────────────────────────────────────────────

const ModRow = memo(function ModRow({ row, onInspect }: { row: ModFlipRow; onInspect: Inspect }) {
  const [rarity, rarityTone] = RARITIES[row.rarity] ?? RARITIES.Common;
  const [pace, paceTone] = LIQUIDITY[row.liquidity] ?? LIQUIDITY.low;
  return (
    <div role="row" className={`${MOD_COLUMNS} border-t border-border/40 py-1 hover:bg-white/5 ${LAZY}`}>
      <span role="cell" className="flex flex-wrap items-center gap-1">
        <span className="font-semibold">{row.name}</span>
        <span className={`orokin-badge ${rarityTone}`}>{rarity}</span>
        {row.high_credit_tax && (
          <span className="orokin-badge text-warning" title="Takas vergisi 1.000.000 kredi">1M Kredi</span>
        )}
      </span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={0} price={row.r0_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={row.max_rank} price={row.r10_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right">
        {decimal(row.endo_cost)}
        <span className="block text-10 text-muted" title="Yükseltmenin kredi maliyeti">{formatCompact(row.credit_cost)} kredi</span>
      </span>
      <span role="cell" className={`text-right font-bold ${gainTone(row.flip_profit)}`}>
        {signed(row.flip_profit)}
        <span className="block text-10 font-normal text-muted" title="Kârın R0 alış fiyatına oranı">{signedPct(row.roi_pct)}</span>
      </span>
      <span role="cell" className="text-right font-bold text-orokin-bright">{fine(row.plat_per_1k_endo)}p</span>
      <span role="cell" className="text-right">
        {decimal(row.endo_per_plat)}
        <span className="block text-10 text-muted">{decimal(row.dissolve_endo)} Endo</span>
      </span>
      <span role="cell">
        <span className={`orokin-badge ${paceTone}`} title={`Dönem hacmi: R0 ${decimal(row.r0_volume)} · R${row.max_rank} ${decimal(row.r10_volume)}`}>
          {pace} · {decimal(row.r10_daily_vol)}/gün
        </span>
      </span>
    </div>
  );
});

function ModEndo({ report, onInspect }: Props) {
  const rows = report.mod_flips;
  const [filter, setFilter] = useState<ModFlipFilter>(
    { query: "", hideHighTax: false, rarity: "all", liquidity: "all", sortBy: "platPer1kEndo" });
  const [limit, setLimit] = useState(PAGE);
  const shown = useMemo(() => filterModFlips(rows, filter), [rows, filter]);
  const { hideHighTax } = filter;
  // A mod the player has ruled out should not be the headline either.
  const { bestPlatPerEndo, bestFlip, bestEndoPerPlat } = useMemo(
    () => summarizeModFlips(hideHighTax ? rows.filter(r => !r.high_credit_tax) : rows), [rows, hideHighTax]);
  /** A new filter starts from the first page again. */
  const change = (part: Partial<ModFlipFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };

  return (
    <Panel title="Mod Endo ROI (R0→Max)" hint={`${shown.length} mod · R0 al, Endo ile yükselt, max rank sat`}>
      <Kpis>
        <Kpi label="En İyi Plat / 1k Endo" value={bestPlatPerEndo?.name ?? "—"} tone="text-orokin-bright"
          note={bestPlatPerEndo ? `${fine(bestPlatPerEndo.plat_per_1k_endo)}p / 1.000 Endo · ${decimal(bestPlatPerEndo.r10_daily_vol)}/gün` : "kârlı mod yok"}
          title="Harcanan her 1.000 Endo için en çok platin getiren mod" />
        <Kpi label="En Yüksek Flip Kârı" value={bestFlip?.name ?? "—"} tone="text-success"
          note={bestFlip ? `${signed(bestFlip.flip_profit)} · ${decimal(bestFlip.endo_cost)} Endo` : "kârlı mod yok"}
          title="Max rank satış fiyatı ile R0 alış fiyatı arasındaki en büyük fark" />
        <Kpi label="En İyi Endo / Plat" value={bestEndoPerPlat?.name ?? "—"} tone="text-void-teal"
          note={bestEndoPerPlat ? `1p başına ${decimal(bestEndoPerPlat.endo_per_plat)} Endo` : "veri yok"}
          title="Max rank kopyası eritmek için alındığında platin başına en çok Endo veren mod" />
      </Kpis>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <label className="flex cursor-pointer items-center gap-1 text-12">
          <input type="checkbox" checked={hideHighTax} onChange={e => change({ hideHighTax: e.target.checked })} />
          1M Kredi Vergisi (Primed/Archon) Gizle
        </label>
        <Select value={filter.rarity} onChange={rarity => change({ rarity })} label="Nadirlik" options={[
          ["all", "Tüm nadirlikler"], ["Common", RARITIES.Common[0]], ["Uncommon", RARITIES.Uncommon[0]],
          ["Rare", RARITIES.Rare[0]], ["Legendary", RARITIES.Legendary[0]],
        ]} />
        <Select value={filter.liquidity} onChange={liquidity => change({ liquidity })} label="Likidite" options={[
          ["all", "Tüm likidite"], ["high", "Yüksek"], ["mediumPlus", "Orta+"], ["low", "Düşük"],
        ]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Mod ara…" />
        <Select<ModFlipSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sıralama" options={[
          ["platPer1kEndo", "Plat / 1k Endo"], ["flipProfit", "Flip Kârı"], ["valueScore", "Değer Skoru"],
          ["endoPerPlat", "Endo / Plat"], ["volume", "Max Rank Günlük Hacim"], ["r10Price", "Max Rank Fiyatı"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "R0 ve max rank fiyatı bilinen mod yok; Yenile ile tekrar deneyin." : "Eşleşen mod yok."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Mod Endo getirisi" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${MOD_COLUMNS} ${HEAD}`}>
              <span role="columnheader">Mod</span>
              <span role="columnheader" className="text-right">R0 Alış</span>
              <span role="columnheader" className="text-right">Max Satış</span>
              <span role="columnheader" className="text-right" title="R0'dan max ranka yükseltmek için gereken Endo ve kredi">Endo Maliyeti</span>
              <span role="columnheader" className="text-right">Flip Kârı</span>
              <span role="columnheader" className="text-right">Plat / 1k Endo</span>
              <span role="columnheader" className="text-right" title="Max rank kopyası eritmek için alındığında platin başına Endo ve eritince çıkan Endo">Endo / Plat</span>
              <span role="columnheader" title="Max rank günlük satışı">Likidite</span>
            </div>
            {shown.slice(0, limit).map(row => <ModRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <Pager total={shown.length} limit={limit} onChange={setLimit} />
      <p className="mt-2 text-10 text-muted">Kâr hesabına yükseltme ve takas için harcanan kredi dahil değildir.</p>
    </Panel>
  );
}

// ─── Arcanes ──────────────────────────────────────────────────────────────────

const ArcaneRow = memo(function ArcaneRow({ row, onInspect }: { row: ArcaneArbitrageRow; onInspect: Inspect }) {
  const [label, tone] = VERDICTS[row.verdict] ?? VERDICTS.partial;
  return (
    <div role="row" className={`${ARCANE_COLUMNS} border-t border-border/40 py-1 hover:bg-white/5 ${LAZY}`}>
      <span role="cell">
        <span className="font-semibold">{row.name}</span>
        <span className="block text-10 text-muted">R{row.max_rank} için {row.copies_to_max} adet</span>
      </span>
      <span role="cell"><span className={`orokin-badge whitespace-nowrap ${tone}`}>{label}</span></span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={0} price={row.r0_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right"><RankPrice slug={row.slug} name={row.name} rank={row.max_rank} price={row.max_price} onInspect={onInspect} /></span>
      <span role="cell" className="text-right">
        {plat(row.r0_total_cost)}
        <span className="block text-10 text-muted" title="Max rank fiyatının tek kopyaya düşen payı">Max adet başı {plat(row.max_unit_equiv)}</span>
      </span>
      <span role="cell" className={`text-right font-bold ${tone}`} title="Max rank fiyatı − R0 kopyaların toplamı">
        {signed(row.diff)}
        {row.margin_pct != null && <span className="block text-10 font-normal text-muted">%{decimal(Math.abs(row.margin_pct))}</span>}
      </span>
      <span role="cell" className="text-right">
        <b className="text-void-teal">{decimal(row.vosfor_per_plat)}</b>
        <span className="block text-10 text-muted" title="Eritince çıkan Vosfor: R0 · Max rank">{decimal(row.base_vosfor)} · {decimal(row.max_vosfor)}</span>
      </span>
      <span role="cell" className="text-right text-11" title="Günlük ortalama satış: R0 · Max rank">
        {decimal(row.r0_daily_vol)} · {decimal(row.max_daily_vol)}
      </span>
    </div>
  );
});

function Arcanes({ report, onInspect }: Props) {
  const rows = report.arcane_arbitrage;
  const [filter, setFilter] = useState<ArcaneFilter>({ query: "", verdict: "all", maxRank: "all", sortBy: "vosforPerPlat" });
  const [limit, setLimit] = useState(PAGE);
  const ranks = useMemo(() => [...new Set(rows.map(r => r.max_rank))].sort((a, b) => b - a), [rows]);
  const maxRank = filter.maxRank === "all" ? "all" : stillOffered(filter.maxRank, ranks, "all" as const);
  const shown = useMemo(() => filterArcaneArbitrage(rows, { ...filter, maxRank }), [rows, filter, maxRank]);
  const { bestMerge, bestSellR0, cheapestVosfor } = useMemo(() => summarizeArcanes(rows), [rows]);
  const change = (part: Partial<ArcaneFilter>) => { setFilter({ ...filter, ...part }); setLimit(PAGE); };

  return (
    <Panel title="Arcane R0↔Max & Vosfor/Plat" hint={`${shown.length} arcane · birleştir, tek tek sat veya erit`}>
      <Kpis>
        <Kpi label="En Kârlı Birleştirme" value={bestMerge?.name ?? "—"} tone="text-void-teal"
          note={bestMerge ? `${signed(bestMerge.diff)} · ${bestMerge.copies_to_max} adet R0 · Max ${decimal(bestMerge.max_daily_vol)}/gün` : "fırsat yok"}
          title="R0 kopyaları toplayıp max rank satmanın en büyük kârı" />
        <Kpi label="En Yüksek R0 > Max Farkı" value={bestSellR0?.name ?? "—"} tone="text-orokin-bright"
          note={bestSellR0 ? `R0 satış ${plat(Math.abs(bestSellR0.diff ?? 0))} fazla · R0 ${decimal(bestSellR0.r0_daily_vol)}/gün` : "fırsat yok"}
          title="Kopyaları birleştirmeden tek tek satmanın en büyük avantajı" />
        <Kpi label="En Ucuz Vosfor / Plat" value={cheapestVosfor?.name ?? "—"} tone="text-success"
          note={cheapestVosfor ? `1p başına ${decimal(cheapestVosfor.vosfor_per_plat)} Vosfor · R0 ${decimal(cheapestVosfor.r0_daily_vol)}/gün` : "veri yok"}
          title="Eritmek için alındığında platin başına en çok Vosfor veren arcane" />
      </Kpis>

      <div className="mb-2 flex flex-wrap items-center gap-2">
        <Select value={filter.verdict} onChange={verdict => change({ verdict })} label="Karar" options={[
          ["all", "Tüm kararlar"], ["mergeSell", VERDICTS.mergeSell[0]], ["sellR0", VERDICTS.sellR0[0]],
          ["fair", VERDICTS.fair[0]], ["partial", VERDICTS.partial[0]],
        ]} />
        <Select value={String(maxRank)} label="Max rank"
          onChange={rank => change({ maxRank: rank === "all" ? "all" : Number(rank) })}
          options={[["all", "Tüm ranklar"], ...ranks.map((r): [string, string] => [String(r), `Max R${r}`])]} />
        <Search value={filter.query} onChange={query => change({ query })} label="Arcane ara…" />
        <Select<ArcaneSort> value={filter.sortBy} onChange={sortBy => change({ sortBy })} label="Sıralama" options={[
          ["vosforPerPlat", "Vosfor / Plat"], ["mergeProfit", "Birleştirme Kârı"], ["r0Advantage", "R0 Satış Avantajı"],
          ["maxPrice", "Max Rank Fiyatı"], ["maxVolume", "Max Rank Hacmi"],
        ]} />
      </div>

      {shown.length === 0 ? (
        <Empty>{rows.length === 0 ? "Fiyatlanabilen arcane yok; Yenile ile tekrar deneyin." : "Eşleşen arcane yok."}</Empty>
      ) : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Arcane R0 ve max rank karşılaştırması" className="min-w-220 text-12 tabular-nums">
            <div role="row" className={`${ARCANE_COLUMNS} ${HEAD}`}>
              <span role="columnheader">Arcane</span>
              <span role="columnheader">Karar</span>
              <span role="columnheader" className="text-right">R0</span>
              <span role="columnheader" className="text-right">Max Rank</span>
              <span role="columnheader" className="text-right" title="Max rank için gereken R0 kopyaların toplam fiyatı">R0 Toplamı</span>
              <span role="columnheader" className="text-right">Fark</span>
              <span role="columnheader" className="text-right">Vosfor / Plat</span>
              <span role="columnheader" className="text-right" title="Günlük ortalama satış: R0 · Max rank">Hacim/gün</span>
            </div>
            {shown.slice(0, limit).map(row => <ArcaneRow key={row.slug} row={row} onInspect={onInspect} />)}
          </div>
        </div>
      )}
      <Pager total={shown.length} limit={limit} onChange={setLimit} />
    </Panel>
  );
}

// ─── Packs ────────────────────────────────────────────────────────────────────

function PackItems({ items, dissolvePlat, minDailyVol, onInspect }: {
  items: ArcanePackItem[]; dissolvePlat: number; minDailyVol: number; onInspect: Inspect;
}) {
  const sorted = useMemo(() => [...items].sort((a, b) => b.unit_price - a.unit_price || a.name.localeCompare(b.name, "tr")), [items]);
  return (
    <div className="mx-2 mb-2 rounded-6 border border-border/60 bg-white/3 p-2 text-11">
      {sorted.map(item => {
        const sells = sellsPackItem(item, dissolvePlat, minDailyVol);
        return (
          <div key={item.slug} className={`flex flex-wrap items-center gap-x-3 border-t border-border/30 py-1 first:border-t-0 ${LAZY}`}>
            <span className="min-w-40 flex-1 font-semibold">
              {item.name} <span className="font-normal text-muted">{item.tier}</span>
            </span>
            <span className="w-28 text-right text-muted" title="Her çekilişte düşme olasılığı">şans {formatChance(item.drop_chance_pct)}</span>
            <span className="w-24 text-right text-muted">{decimal(item.daily_volume)}/gün</span>
            <RankPrice slug={item.slug} name={item.name} rank={0} price={item.unit_price} onInspect={onInspect} />
            <span className="w-32 text-right">
              <span className={`orokin-badge whitespace-nowrap ${sells ? "text-success" : "text-warning"}`}
                title={sells ? "Fiyatı ve hacmi eşiklerin üstünde"
                  : item.unit_price <= 0 ? "Satış verisi yok" : item.unit_price < dissolvePlat ? "Fiyatı eritme eşiğinin altında" : "Günlük hacmi eşiğin altında"}>
                {sells ? "Sat" : `Erit → ${decimal(item.base_vosfor)} Vosfor`}
              </span>
            </span>
          </div>
        );
      })}
    </div>
  );
}

const PackRow = memo(function PackRow({ pack, ev, open, dissolvePlat, minDailyVol, onToggle, onInspect }: {
  pack: ArcanePackRow; ev: PackEv; open: boolean; dissolvePlat: number; minDailyVol: number;
  onToggle: (key: string) => void; onInspect: Inspect;
}) {
  return (
    <div role="rowgroup" className={`border-t border-border/40 ${LAZY}`}>
      <div role="row" className={`${PACK_COLUMNS} py-1.5 hover:bg-white/5`}>
        <span role="cell">
          <span className="font-semibold">{pack.name}</span>
          <span className="block text-10 text-muted">{pack.arcane_count} arcane · {pack.priced_count} fiyatlı</span>
        </span>
        <span role="cell" className="text-right">{formatChance(pack.legendary_chance_pct)}</span>
        <span role="cell" className="text-right">{ev.keptCount}/{pack.items.length}</span>
        <span role="cell" className="text-right text-price-platinum">{plat(ev.directEv)}</span>
        <span role="cell" className="text-right">%{decimal(ev.recycleFraction * 100)}</span>
        <span role="cell" className="text-right font-bold text-orokin-bright">{plat(ev.totalEv)}</span>
        <span role="cell" className="text-right font-bold text-price-platinum">{plat(ev.platPer1kVosfor)}</span>
        <span role="cell" className="text-right">
          <button className={BTN} aria-expanded={open} aria-label={`${pack.name} arcane listesi`} onClick={() => onToggle(pack.key)}>İçerik</button>
        </span>
      </div>
      {open && <PackItems items={pack.items} dissolvePlat={dissolvePlat} minDailyVol={minDailyVol} onInspect={onInspect} />}
    </div>
  );
});

function Slider({ label, title, value, max, unit, onChange }: {
  label: string; title: string; value: number; max: number; unit: string; onChange: (v: number) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-12" title={title}>
      {label}
      <input type="range" min={0} max={max} step={1} value={value} aria-valuetext={`${value}${unit}`}
        onChange={e => onChange(Number(e.target.value))} className="w-36 cursor-pointer accent-(--color-orokin)" />
      <b className="w-14 text-orokin-bright tabular-nums">{value}{unit}</b>
    </label>
  );
}

function Packs({ report, onInspect }: Props) {
  const { arcane_packs: packs, arcane_arbitrage: arcanes } = report;
  const [dissolvePlat, setDissolvePlat] = useState(10);
  const [minDailyVol, setMinDailyVol] = useState(1);
  const [open, setOpen] = useState<string | null>(null);
  const toggle = useCallback((key: string) => setOpen(current => (current === key ? null : key)), []);

  const rows = useMemo(() => packs
    .map(pack => ({ pack, ev: calcPackEv(pack.items, dissolvePlat, minDailyVol) }))
    .sort((a, b) => b.ev.totalEv - a.ev.totalEv || a.pack.name.localeCompare(b.pack.name, "tr")),
  [packs, dissolvePlat, minDailyVol]);
  const { bestPack, bestEv, cheapestVosfor, cost200, netPackRoiPct } = useMemo(
    () => summarizeVosforRoi(packs, arcanes, dissolvePlat, minDailyVol), [packs, arcanes, dissolvePlat, minDailyVol]);

  return (
    <Panel title="Loid 200 Vosfor Paket EV" hint={`${packs.length} koleksiyon · paket başına 3 arcane`}>
      <Kpis>
        <Kpi label="En Kârlı Koleksiyon" value={bestPack?.name ?? "—"} tone="text-orokin-bright"
          note={bestEv ? `paket başına ${plat(bestEv.totalEv)} beklenen değer` : "bu eşiklerde satılacak arcane yok"}
          title="Eritilenlerden alınan yeni paketler dahil en yüksek beklenen değer" />
        <Kpi label="Plat / 1k Vosfor" value={plat(bestEv?.platPer1kVosfor ?? null)} tone="text-price-platinum"
          note="en kârlı koleksiyonda, 1.000 Vosfor = 5 paket" />
        <Kpi label="Net Paket ROI" value={netPackRoiPct == null ? "—" : signedPct(netPackRoiPct)} tone={gainTone(netPackRoiPct)}
          note={cheapestVosfor && cost200 != null ? `${PACK_VOSFOR} Vosfor ≈ ${plat(cost200)} · ${cheapestVosfor.name} eriterek` : "Vosfor kaynağı fiyatı yok"}
          title="Vosfor'u en ucuz arcane'i eriterek alırsan en kârlı paketin net getirisi" />
      </Kpis>

      <div className="mb-2 flex flex-wrap items-center gap-x-5 gap-y-2">
        <Slider label="Eritme Eşiği" title="Bundan ucuz arcane'ler satılmaz, eritilir" value={dissolvePlat} max={50} unit="p" onChange={setDissolvePlat} />
        <Slider label="Min Günlük Hacim" title="Bundan yavaş satan arcane'ler eritilir" value={minDailyVol} max={10} unit="/gün" onChange={setMinDailyVol} />
      </div>

      {rows.length === 0 ? <Empty>Koleksiyon verisi yok; Yenile ile tekrar deneyin.</Empty> : (
        <div className="overflow-x-auto">
          <div role="table" aria-label="Loid arcane koleksiyonları" className="min-w-200 text-12 tabular-nums">
            <div role="row" className={`${PACK_COLUMNS} ${HEAD}`}>
              <span role="columnheader">Koleksiyon</span>
              <span role="columnheader" className="text-right" title="Her çekilişte efsanevi arcane olasılığı">Efsanevi Şansı</span>
              <span role="columnheader" className="text-right" title="Eşiklere göre satılacak arcane sayısı">Satılacak</span>
              <span role="columnheader" className="text-right" title="Tek paketten satılanların beklenen değeri">Doğrudan EV</span>
              <span role="columnheader" className="text-right" title="Eritilenlerin karşıladığı yeni paket oranı">Geri Dönüşüm</span>
              <span role="columnheader" className="text-right" title="Doğrudan EV ÷ (1 − geri dönüşüm)">Toplam EV</span>
              <span role="columnheader" className="text-right">Plat / 1k Vosfor</span>
              <span role="columnheader"><span className="sr-only">Ayrıntı</span></span>
            </div>
            {rows.map(({ pack, ev }) => (
              <PackRow key={pack.key} pack={pack} ev={ev} open={open === pack.key} dissolvePlat={dissolvePlat}
                minDailyVol={minDailyVol} onToggle={toggle} onInspect={onInspect} />
            ))}
          </div>
        </div>
      )}
      <p className="mt-2 text-10 text-muted">
        Beklenen değer çok sayıda paketin ortalamasıdır; tek bir paketin sonucu çok farklı olabilir. Fiyatlar R0 içindir.
        Koleksiyon içerikleri ve düşme şansları yaklaşıktır; satın almadan önce oyundaki listeyle karşılaştırın.
      </p>
    </Panel>
  );
}

// ─── Template ─────────────────────────────────────────────────────────────────

export function EndoVosfor({ report, onInspect }: Props) {
  const [section, setSection] = useState<Section>("mods");
  return (
    <div className="space-y-2">
      <div className="flex">
        <Segments value={section} onChange={setSection} label="Bölüm" options={[
          ["mods", "⚡ Mod Endo ROI (R0→Max)"],
          ["arcanes", "🔮 Arcane R0↔Max & Vosfor/Plat"],
          ["packs", "📦 Loid 200 Vosfor Paket EV"],
        ]} />
      </div>
      {section === "mods" && <ModEndo report={report} onInspect={onInspect} />}
      {section === "arcanes" && <Arcanes report={report} onInspect={onInspect} />}
      {section === "packs" && <Packs report={report} onInspect={onInspect} />}
    </div>
  );
}
