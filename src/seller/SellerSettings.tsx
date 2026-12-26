import { memo, useEffect, useState } from "react";
import type { SellerConfig } from "./types";

type NumberKey = "maxListings" | "minPrice" | "minWeeklySales" | "dailyTrades" | "cycleMinutes" | "risingMarginPct";
type SwitchKey = "sellSingles" | "keepUnbuiltSets" | "autoStatus" | "resumeOnStart" | "autoCopyThankYou";

const NUMBERS: { key: NumberKey; label: string; hint: string; min: number; max: number }[] = [
  { key: "maxListings", label: "En çok açık ilan", hint: "Kalanlar sırada bekler, yer açıldıkça ilana girer.", min: 1, max: 100 },
  { key: "minPrice", label: "En düşük fiyat (p)", hint: "Bundan ucuz mod, arcane ve relicler satılmaz.", min: 1, max: 1000 },
  { key: "minWeeklySales", label: "En az haftalık satış", hint: "Daha az satılan eşyalar uzun süre bekler, o yüzden atlanır.", min: 0, max: 10000 },
  { key: "dailyTrades", label: "Günlük takas hakkı", hint: "Ustalık rütben kadar. Dolunca görünmez olur. 0: sınır yok.", min: 0, max: 100 },
  { key: "cycleMinutes", label: "Karar aralığı (dakika)", hint: "Fiyatlar ve envanter bu sıklıkta yeniden bakılır.", min: 5, max: 240 },
  { key: "risingMarginPct", label: "Yükseliş kâr marjı (%)", hint: "Fiyatı yükselen, çok satan eşyalar ilk 48 saat daha pahalıya konur. 0: kapalı.", min: 0, max: 50 },
];

const SWITCHES: { key: SwitchKey; label: string; hint: string }[] = [
  { key: "keepUnbuiltSets", label: "Yapmadığım prime'ların parçalarını sakla", hint: "En az yarısı toplanmış setlerden bir takım ayrılır." },
  { key: "sellSingles", label: "Tek kopya mod ve arcane'leri de sat", hint: "Kapalıyken her birinden bir tane sende kalır." },
  { key: "autoStatus", label: "Çevrimiçi durumumu yönet", hint: "Warframe açıkken “oyunda”, kapalıyken görünmez." },
  { key: "resumeOnStart", label: "Program açılınca canlı satışa devam et", hint: "Yalnızca kapanırken canlıysa." },
  { key: "autoCopyThankYou", label: "Takas bitince teşekkür mesajını otomatik panoya kopyala", hint: "Oyuna tuş basmaz; sadece panoya kopyalar, Ctrl+V + Enter ile gönderirsin." },
];

function SellerSettings({ config, onSave }: { config: SellerConfig; onSave: (c: SellerConfig) => void }) {
  const [draft, setDraft] = useState<Record<NumberKey, string>>(() => numbers(config));
  // Values the backend clamped, or changed elsewhere, show up here again.
  useEffect(() => setDraft(numbers(config)), [config.maxListings, config.minPrice, config.minWeeklySales, config.dailyTrades, config.cycleMinutes, config.risingMarginPct]);

  const [thankYou, setThankYou] = useState(config.thankYouMessage);
  useEffect(() => setThankYou(config.thankYouMessage), [config.thankYouMessage]);
  const commitThankYou = () => {
    const value = thankYou.trim();
    setThankYou(value);
    if (value !== config.thankYouMessage) onSave({ ...config, thankYouMessage: value });
  };

  const commit = (key: NumberKey, min: number, max: number) => {
    const n = Math.round(Number(draft[key]));
    if (!draft[key].trim() || !Number.isFinite(n)) return setDraft(numbers(config));
    const value = Math.min(max, Math.max(min, n));
    setDraft({ ...draft, [key]: String(value) });
    if (value !== config[key]) onSave({ ...config, [key]: value });
  };

  return (
    <div className="flex max-w-150 flex-col gap-3 p-4 text-12">
      {NUMBERS.map(({ key, label, hint, min, max }) => (
        <label key={key} className="flex items-center gap-4">
          <span className="flex-1"><span className="font-semibold">{label}</span><br /><span className="text-muted">{hint}</span></span>
          <input type="number" min={min} max={max} value={draft[key]}
            onChange={e => setDraft({ ...draft, [key]: e.target.value })}
            onBlur={() => commit(key, min, max)}
            onKeyDown={e => e.key === "Enter" && e.currentTarget.blur()}
            className="w-20 rounded-5 border border-border bg-background px-2 py-1 text-right text-foreground" />
        </label>
      ))}
      <label className="flex flex-col gap-1">
        <span><span className="font-semibold">Takas sonrası teşekkür kalıbı</span><br />
          <span className="text-muted">Takas bitince /w &lt;oyuncu&gt; ile başlayan kopyalanabilir mesaj üretilir. Boş bırakırsan kapalı.</span></span>
        <input type="text" maxLength={200} value={thankYou}
          onChange={e => setThankYou(e.target.value)}
          onBlur={commitThankYou}
          onKeyDown={e => e.key === "Enter" && e.currentTarget.blur()}
          className="rounded-5 border border-border bg-background px-2 py-1 text-foreground" />
      </label>
      {SWITCHES.map(({ key, label, hint }) => (
        <label key={key} className="flex cursor-pointer items-center gap-4">
          <span className="flex-1"><span className="font-semibold">{label}</span><br /><span className="text-muted">{hint}</span></span>
          <input type="checkbox" checked={config[key]} onChange={e => onSave({ ...config, [key]: e.target.checked })} className="size-4 accent-accent" />
        </label>
      ))}
      <p className="text-muted">Kilitli eşya: {config.locked.length || "yok"}{config.locked.length > 0 && ". Kilidi Tutulan sekmesinden açabilirsin."}</p>
    </div>
  );
}

// Every new snapshot brings a new config object, so compare what is in it.
export default memo(SellerSettings, (a, b) => a.onSave === b.onSave && JSON.stringify(a.config) === JSON.stringify(b.config));

function numbers(c: SellerConfig): Record<NumberKey, string> {
  return {
    maxListings: String(c.maxListings), minPrice: String(c.minPrice), minWeeklySales: String(c.minWeeklySales),
    dailyTrades: String(c.dailyTrades), cycleMinutes: String(c.cycleMinutes),
    risingMarginPct: String(c.risingMarginPct),
  };
}
