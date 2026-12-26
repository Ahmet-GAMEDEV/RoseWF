// The inline "🔔 Alarm Kur" form of the market popup.
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { BTN } from "../seller/tableTools";
import { parsePrice, SIDE_LABEL, suggestedTargetPrice, type WatchSide } from "../seller/watchlistLogic";

export default function WatchForm({ slug, name, rank, subtype, bestSell, bestBuy, onDone }: {
  slug: string; name: string; rank: number | null; subtype: string | null;
  bestSell?: number | null; bestBuy?: number | null;
  onDone: (confirmation: string | null) => void;
}) {
  const [side, setSide] = useState<WatchSide>("buy");
  // Until the player types, the field follows the order book as it arrives.
  const [typed, setTyped] = useState<string | null>(null);
  const [ingameOnly, setIngameOnly] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const text = typed ?? String(suggestedTargetPrice(side, bestSell, bestBuy));
  const price = parsePrice(text);

  const choose = (next: WatchSide) => { setSide(next); setTyped(null); };
  const save = () => {
    if (price == null || saving) return;
    setSaving(true);
    setError("");
    invoke("watchlist_add", { watch: { slug, name, side, targetPrice: price, rank, subtype, ingameOnly } })
      .then(() => onDone(`✓ Alarm kuruldu: ${SIDE_LABEL[side]} ${price}p`))
      .catch(e => { setError(String(e)); setSaving(false); });
  };

  return (
    <form className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border/50 bg-black/12 px-4 py-2 text-12"
      onSubmit={e => { e.preventDefault(); save(); }}>
      <div className="flex gap-1" role="group" aria-label="Yön">
        {(Object.keys(SIDE_LABEL) as WatchSide[]).map(s => (
          <button key={s} type="button" aria-pressed={s === side} onClick={() => choose(s)}
            className={`${BTN} ${s === side ? "!border-orokin text-orokin-bright" : "text-muted"}`}>
            {SIDE_LABEL[s]}
          </button>
        ))}
      </div>
      <input type="number" min={1} step={1} value={text} onChange={e => setTyped(e.target.value)} aria-label="Hedef fiyat"
        className="w-20 rounded-4 border border-border/80 bg-black/25 px-2 py-1 text-12 text-foreground outline-none focus:border-orokin" />
      <span className="text-ducat">p</span>
      {(rank != null || subtype) && (
        <span className="orokin-badge text-muted">{[rank != null ? `rank ${rank}` : null, subtype].filter(Boolean).join(", ")}</span>
      )}
      <label className="flex items-center gap-1 text-11 text-muted">
        <input type="checkbox" checked={ingameOnly} onChange={e => setIngameOnly(e.target.checked)} />
        Sadece oyunda (ingame)
      </label>
      <button type="submit" className={`${BTN} ml-auto !border-orokin/60 text-orokin-bright`} disabled={price == null || saving}>Kaydet</button>
      <button type="button" className={BTN} onClick={() => onDone(null)}>Vazgeç</button>
      {error && <p className="w-full text-11 text-danger" role="alert">{error}</p>}
    </form>
  );
}
