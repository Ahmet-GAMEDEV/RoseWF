import { memo, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Empty, Kpi, Panel } from "./cards";
import { opportunities } from "./insights";
import { buyerWhisper, detail, ItemName, lineValue, TrendBadge, type InspectedItem } from "./lines";
import { BTN, CopyButton } from "./tableTools";
import type { SellerState, SellLine } from "./types";
import WatchlistPanel from "./WatchlistPanel";
import type { WfmItem } from "../types/market";

const ROW = "flex flex-wrap items-center gap-x-3 gap-y-1 rounded-6 px-2 py-1.5 hover:bg-white/5";

function Name({ line, note, onInspect }: { line: SellLine; note?: string; onInspect?: (item: InspectedItem) => void }) {
  return (
    <div className="min-w-44 flex-1">
      <div className="truncate font-semibold"><ItemName item={line} onInspect={onInspect} className="max-w-full truncate align-bottom" /></div>
      <div className="text-11 text-muted">{note ?? detail(line)}</div>
    </div>
  );
}

type Status = Pick<SellerState, "mode" | "busy" | "error">;

function NoPlan({ state, onChanged }: { state: Status; onChanged: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const start = () => {
    setError(null);
    invoke("seller_set_mode", { mode: "trial" }).catch(e => setError(String(e))).finally(onChanged);
  };
  const stopped = state.mode === "stopped";
  const shown = error ?? state.error;
  return (
    <div className="flex flex-1 shrink-0 items-center justify-center p-3">
      <div className="orokin-card max-w-110 p-6 text-center">
        <div className="text-22 text-orokin" aria-hidden="true">◈</div>
        <h2 className="mt-1 text-16 font-bold">Henüz fırsat listesi yok</h2>
        <p className="mt-2 text-12 text-muted">
          {stopped
            ? "Alıcılar ve fiyat trendleri satış planından çıkar. Deneme modu planı hazırlar, hiçbir ilan açmaz."
            : state.busy
              ? "Envanterine ve piyasaya bakıyor, bir dakika kadar sürebilir…"
              : "Plan hazır olunca fırsatlar burada görünür."}
        </p>
        {stopped && <button className={`${BTN} mt-3 !border-orokin/60 !px-4 !py-1.5 text-orokin-bright`} onClick={start}>Deneme moduna geç</button>}
        {shown && <p className="mt-3 text-12 text-danger" role="alert">{shown}</p>}
      </div>
    </div>
  );
}

/** Takes only the parts of the state it shows, so that a new log line or offer
 *  does not render it again. */
function OpportunitiesView({ plan, managed, mode, busy, error, onChanged, onInspect, wfmItems, onItemSearch }: Status &
  Pick<SellerState, "plan" | "managed"> & {
    onChanged: () => void; onInspect?: (item: InspectedItem) => void;
    wfmItems: WfmItem[]; onItemSearch: (open: boolean) => void;
  }) {
  const found = useMemo(() => opportunities(plan), [plan]);
  const listed = useMemo(() => new Map(managed.map(m => [m.key, m.price])), [managed]);

  const { buyers, rising, falling, valuable, cash } = found;
  const best = valuable[0];

  // The watchlist needs no plan and keeps its place when one arrives.
  return (
    <div className="flex h-full flex-col gap-3 overflow-y-auto p-3">
      {plan && (
        <div className="grid shrink-0 grid-cols-2 gap-3 lg:grid-cols-4">
          <Kpi label="Anında nakit" value={`${cash}p`} tone="text-price-platinum"
            note={`${buyers.length} alıcı teklifi`} title="Her alıcıya birer adet satarsan alacağın toplam" />
          <Kpi label="Yükselişteki eşya" value={rising.length} tone="text-success" note="Fiyatı artanlar" />
          <Kpi label="En yüksek potansiyel" value={best ? `${lineValue(best)}p` : "–"} tone="text-orokin-bright"
            note={best ? `${best.name} ×${best.quantity}` : "Planda eşya yok"} title={best?.name} />
          <Kpi label="Düşüş uyarısı" value={falling.length} tone={falling.length ? "text-danger" : "text-foreground"}
            note="Fiyatı gerileyenler" />
        </div>
      )}

      <WatchlistPanel wfmItems={wfmItems} onSearchOpenChange={onItemSearch} onInspect={onInspect} />

      {!plan ? <NoPlan state={{ mode, busy, error }} onChanged={onChanged} /> : <>
      <Panel title="Anında Alıcılar" hint="Oyunda şu an alım emri veren oyuncular, en yüksek teklif önce" className="shrink-0">
        {buyers.length === 0 && <Empty>Şu an bekleyen alıcı yok.</Empty>}
        <ul>
          {buyers.map(l => {
            const posted = listed.get(l.key);
            const asked = posted ?? l.price;
            const gap = l.buyer.price - asked;
            return (
              <li key={l.key} className={ROW}>
                <Name line={l} onInspect={onInspect} />
                <span className="text-12 text-muted tabular-nums">{posted == null ? "Plan fiyatın" : "İlanın"} {asked}p</span>
                <span className="min-w-40 text-12 tabular-nums">
                  <strong className="text-price-platinum">{l.buyer.price}p</strong> <span className="text-muted">{l.buyer.user}</span>
                </span>
                <span className={`orokin-badge tabular-nums ${gap < 0 ? "text-warning" : "text-success"}`} title="Alıcı teklifi ile fiyatının farkı">
                  {gap > 0 ? "+" : ""}{gap}p
                </span>
                <CopyButton label="Fısıltı kopyala" text={buyerWhisper(l, l.buyer)} />
              </li>
            );
          })}
        </ul>
      </Panel>

      <Panel title="Set Tamamlama Fırsatları" hint="Tek parça türü eksik; fiyatlar son satışlara göre tahmindir" className="shrink-0">
        {!plan.nearSets?.length && <Empty>Şu an tamamlamaya değer set yok.</Empty>}
        <ul>
          {plan.nearSets?.map(n => (
            <li key={n.setSlug} className={ROW}>
              <div className="min-w-44 flex-1">
                <div className="truncate font-semibold">
                  <ItemName item={{ slug: n.setSlug, name: n.setName }} onInspect={onInspect} className="max-w-full truncate align-bottom" />
                </div>
                <div className="text-11 text-muted">
                  {n.ownedParts}/{n.totalParts} parça · elindekiler tek tek ~{n.ownedValue}p ·{" "}
                  {n.built ? "zaten yaptın, satmak için tamamla" : "henüz yapmadın"}
                </div>
              </div>
              <span className="min-w-40 text-12 text-muted tabular-nums">
                Eksik: <span className="text-foreground">{n.missingName}{n.missingQty > 1 && ` ×${n.missingQty}`}</span> ~{n.missingCost}p
              </span>
              <span className="text-12 text-muted tabular-nums">Set <strong className="text-price-platinum">{n.setValue}p</strong></span>
              <span className="orokin-badge text-success tabular-nums" title="Set değeri − elindeki parçalar − eksik parçanın maliyeti">
                +{n.netProfit}p kâr
              </span>
              <button type="button" className={BTN} disabled={!onInspect}
                onClick={() => onInspect?.({ slug: n.missingSlug, name: n.missingName })}>
                Eksik parçayı incele
              </button>
            </li>
          ))}
        </ul>
      </Panel>

      <Panel title="Yükseliş Trendindeki Eşyalar (Yüksek Marj)" hint="Son 7 gün, 15–90 gün öncesine göre" className="shrink-0">
        {rising.length === 0 && <Empty>Fiyatı yükselen eşya yok.</Empty>}
        <ul>
          {rising.map(l => {
            const gap = l.price - l.value;
            return (
              <li key={l.key} className={ROW}>
                <Name line={l} onInspect={onInspect} />
                <TrendBadge line={l} />
                <span className="text-12 text-muted tabular-nums">
                  Gerçek satış {l.value.toFixed(1)}p → hedef <strong className="text-price-platinum">{l.price}p</strong>
                  {" "}<span className={gap < 0 ? "text-warning" : "text-success"}>({gap >= 0 ? "+" : ""}{gap.toFixed(1)}p)</span>
                </span>
                <span className="text-12 text-muted tabular-nums">Haftalık {Math.round(l.weekly)}</span>
                {l.marginNote && <span className="w-full text-11 text-success">{l.marginNote}</span>}
              </li>
            );
          })}
        </ul>
      </Panel>

      <div className="grid shrink-0 gap-3 md:grid-cols-2">
        <Panel title="En Değerli Kalemler" hint="Fiyat × adet">
          {valuable.length === 0 && <Empty>Planda eşya yok.</Empty>}
          <ol>
            {valuable.map(l => (
              <li key={l.key} className={ROW}>
                <Name line={l} onInspect={onInspect} note={`${detail(l)} · ${l.quantity} × ${l.price}p`} />
                <strong className="text-12 text-price-platinum tabular-nums">{lineValue(l)}p</strong>
              </li>
            ))}
          </ol>
        </Panel>
        <Panel title="Düşüş Uyarısı" hint="Bekletmeden satmayı düşün">
          {falling.length === 0 && <Empty>Fiyatı düşen eşya yok.</Empty>}
          <ul>
            {falling.map(l => (
              <li key={l.key} className={ROW}>
                <Name line={l} onInspect={onInspect} note={l.marginNote ?? undefined} />
                <TrendBadge line={l} />
                <strong className="text-12 text-price-platinum tabular-nums">{l.price}p</strong>
              </li>
            ))}
          </ul>
        </Panel>
      </div>
      </>}
    </div>
  );
}

export default memo(OpportunitiesView);
