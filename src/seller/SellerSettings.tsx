import { memo, useEffect, useRef, useState, type ChangeEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "../constants/tauri";
import { formatMemoryMb } from "../shared/memoryGuard";
import {
  backupFilename, DEFAULT_TRADE_RESERVE, exportConfigJson, MAX_BACKUP_BYTES, parseConfigImport,
} from "./configBackup";
import { downloadText } from "./exportCsv";
import { parseSlugs, STRATEGIES } from "./format";
import { BTN } from "./tableTools";
import type { BuyConfig, MemoryInfo, MissionStatusMode, Offer, OfferAutoCopy, SellerConfig, Strategy, TradeReserve } from "./types";

type NumberKey = "maxListings" | "minPrice" | "minWeeklySales" | "dailyTrades" | "cycleMinutes" | "risingMarginPct";
type SwitchKey = "sellSingles" | "keepUnbuiltSets" | "autoStatus" | "resumeOnStart" | "autoCopyThankYou" | "minimizeToTray" | "soundAlerts" | "flashTaskbar" | "autoCloseBuyOrders";

interface NumberField {
  key: string;
  label: string;
  hint: string;
  min: number;
  max: number;
  get: (c: SellerConfig) => number;
  set: (c: SellerConfig, value: number) => SellerConfig;
}

const plain = (key: NumberKey, label: string, hint: string, min: number, max: number): NumberField =>
  ({ key, label, hint, min, max, get: c => c[key], set: (c, value) => ({ ...c, [key]: value }) });

const ducat = (band: keyof SellerConfig["ducatThresholds"], range: string, hint: string): NumberField => ({
  key: `ducat-${band}`, label: `Dukat eşiği: ${range} (p)`, hint, min: 1, max: 500,
  get: c => c.ducatThresholds[band],
  set: (c, value) => ({ ...c, ducatThresholds: { ...c.ducatThresholds, [band]: value } }),
});

const buy = (key: Exclude<keyof BuyConfig, "enabled" | "targets">, label: string, hint: string, min: number, max: number): NumberField => ({
  key: `buy-${key}`, label, hint, min, max,
  get: c => c.autoBuy[key],
  set: (c, value) => ({ ...c, autoBuy: { ...c.autoBuy, [key]: value } }),
});
const BUY_NUMBERS: NumberField[] = [
  buy("maxBudget", "Toplam bütçe (p)", "Botun açık alım emirlerinin toplamı bunu aşmaz.", 10, 100000),
  buy("maxOrders", "En çok alım emri (WTB)", "Aynı anda açık tutulan alım emri sayısı.", 1, 10),
  buy("minProfit", "En az net kâr (p)", "Beklenen satış fiyatı tekliften en az bu kadar yüksek olmalı.", 5, 500),
  buy("minMarginPct", "En az marj (%)", "Net kârın teklife oranı.", 10, 80),
  buy("minWeeklySales", "En az haftalık satış", "Aldığını hızlı satabilmen için.", 5, 500),
  buy("maxItemPrice", "En yüksek eşya fiyatı (p)", "Tek eşyaya bundan fazla teklif verilmez.", 10, 5000),
];

const reserveOf = (c: SellerConfig): TradeReserve => c.tradeReserve ?? DEFAULT_TRADE_RESERVE;
const reserve = (key: "reserveTrades" | "minPrice", label: string, hint: string, min: number, max: number): NumberField => ({
  key: `reserve-${key}`, label, hint, min, max,
  get: c => reserveOf(c)[key],
  set: (c, value) => ({ ...c, tradeReserve: { ...reserveOf(c), [key]: value } }),
});

const NUMBERS: NumberField[] = [
  ...BUY_NUMBERS,
  plain("maxListings", "En çok açık ilan", "Kalanlar sırada bekler, yer açıldıkça ilana girer.", 1, 100),
  plain("minPrice", "En düşük fiyat (p)", "Bundan ucuz mod, arcane ve relicler satılmaz.", 1, 1000),
  plain("minWeeklySales", "En az haftalık satış", "Daha az satılan eşyalar uzun süre bekler, o yüzden atlanır.", 0, 10000),
  plain("dailyTrades", "Günlük takas hakkı", "Ustalık rütben kadar. Dolunca görünmez olur. 0: sınır yok.", 0, 100),
  plain("cycleMinutes", "Karar aralığı (dakika)", "Fiyatlar ve envanter bu sıklıkta yeniden bakılır.", 5, 240),
  plain("risingMarginPct", "Yükseliş kâr marjı (%)", "Fiyatı yükselen, çok satan eşyalar ilk 48 saat daha pahalıya konur. 0: kapalı.", 0, 50),
  ducat("low", "15–25d", "Bu dukat değerindeki prime parçalar en az bu fiyata satılır, altı dukata ayrılır."),
  ducat("mid", "45–65d", "Aynı kural, orta değerli parçalar için."),
  ducat("high", "100d", "Aynı kural, en değerli parçalar için."),
  reserve("reserveTrades", "Son kaç takasta devreye girsin", "Bugün bu kadar veya daha az takas hakkın kalınca koruma başlar.", 1, 20),
  reserve("minPrice", "Koruma taban fiyatı (p)", "Koruma sürerken bundan ucuz ilanlar (prime parçalar dahil) kapatılır.", 10, 5000),
  {
    key: "dailyPlatGoal", label: "Günlük platin hedefi (p)", hint: "Bugünkü net kazanç (UTC); alımlar düşülür. 0: kapalı.", min: 0, max: 50000,
    get: c => c.dailyPlatGoal ?? 0,
    set: (c, value) => ({ ...c, dailyPlatGoal: value }),
  },
];

const SWITCHES: { key: SwitchKey; label: string; hint: string }[] = [
  { key: "keepUnbuiltSets", label: "Yapmadığım prime'ların parçalarını sakla", hint: "En az yarısı toplanmış setlerden bir takım ayrılır." },
  { key: "sellSingles", label: "Tek kopya mod ve arcane'leri de sat", hint: "Kapalıyken her birinden bir tane sende kalır." },
  { key: "autoStatus", label: "Çevrimiçi durumumu yönet", hint: "Warframe açıkken “oyunda”, kapalıyken görünmez." },
  { key: "resumeOnStart", label: "Program açılınca canlı satışa devam et", hint: "Yalnızca kapanırken canlıysa." },
  { key: "autoCopyThankYou", label: "Takas bitince teşekkür mesajını otomatik panoya kopyala", hint: "Oyuna tuş basmaz; sadece panoya kopyalar, Ctrl+V + Enter ile gönderirsin." },
  { key: "minimizeToTray", label: "Pencereyi kapatınca sistem tepsisine küçült", hint: "Kapatma tuşu programı kapatmak yerine tepsiye alır; tamamen çıkmak için tepsi ikonuna sağ tıkla." },
  { key: "soundAlerts", label: "Yeni teklifte sesli uyarı çal", hint: "Düşük teklifte farklı bir ton çalar. Takas bitince de kısa bir ses duyarsın." },
  { key: "flashTaskbar", label: "Yeni teklifte görev çubuğunu parlat", hint: "Pencere öndeyken veya tepsideyken parlamaz." },
  { key: "autoCloseBuyOrders", label: "Alım Sonrası WFM Alım Emrini Otomatik Kapat", hint: "Canlı modda, aldığın eşyayla eşleşen alım emrin (elle açtıkların dahil) kapatılır veya adedi düşürülür." },
];

const MISSION_STATUS: Record<MissionStatusMode, string> = {
  off: "Kapalı",
  online: "Görevde Online, Dojo'da Oyunda",
  invisible: "Görevde Görünmez, Dojo'da Oyunda",
};
const OFFER_COPY: Record<OfferAutoCopy, string> = {
  off: "Kapalı",
  invite: "Kabulde /invite kopyala",
  reply: "Kabulde cevabı kopyala",
};

const INPUT = "rounded-6 border border-border bg-background px-2 py-1 text-foreground outline-none focus:border-orokin/60";

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="min-w-0 rounded-10 border border-border bg-background/50 p-3">
      <legend className="px-1 text-13 font-bold text-orokin-bright">{title}</legend>
      <div className="flex flex-col gap-3">{children}</div>
    </fieldset>
  );
}

/** Read when the settings open and on the button; never on a timer. */
function MemoryPanel({ onTrimUiMemory }: { onTrimUiMemory?: () => void }) {
  const [info, setInfo] = useState<MemoryInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ text: string; failed: boolean } | null>(null);
  useEffect(() => { invoke<MemoryInfo>("app_memory_info").then(setInfo).catch(() => {}); }, []);

  const trim = async () => {
    setBusy(true);
    setResult(null);
    try {
      // Read again: the size on screen may be minutes old.
      const before = await invoke<MemoryInfo>("app_memory_info");
      onTrimUiMemory?.();
      const after = await invoke<MemoryInfo>("app_trim_memory");
      setInfo(after);
      setResult({ text: `Temizlendi: ${formatMemoryMb(before.rssBytes)} → ${formatMemoryMb(after.rssBytes)}`, failed: false });
    } catch (e) {
      setResult({ text: `Bellek temizlenemedi: ${e}`, failed: true });
    }
    setBusy(false);
  };

  const cached = (held: boolean | undefined) => (held == null ? "—" : held ? "bellekte" : "boş");
  return (
    <div className="flex flex-col items-start gap-1 border-t border-border pt-3">
      <span className="font-semibold">Bellek Yönetimi</span>
      <span className="text-muted">
        Ana süreç: <strong className="tabular-nums text-foreground">{formatMemoryMb(info?.rssBytes)}</strong>
        {" "}· Oyun verisi: {cached(info?.holdingGameData)} · Eşya kataloğu: {cached(info?.holdingCatalog)}
      </span>
      <button type="button" className={BTN} disabled={busy} onClick={trim}>🧹 Belleği Temizle</button>
      {result && <span className={result.failed ? "text-danger" : "text-success"} role={result.failed ? "alert" : "status"}>{result.text}</span>}
      <span className="text-muted">Tepsiye küçülünce kendiliğinden temizlenir; satış ve bildirimler sürer. Pencereyi çizen WebView2 süreçleri bu sayıya dahil değildir.</span>
    </div>
  );
}

/** Resolves to whether the backend took the settings. */
type SaveConfig = (c: SellerConfig) => Promise<boolean>;

function BackupPanel({ config, onSave }: { config: SellerConfig; onSave: SaveConfig }) {
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ text: string; warnings: string[]; failed: boolean } | null>(null);
  const failed = (text: string) => setResult({ text, warnings: [], failed: true });

  const save = () => {
    try {
      downloadText(backupFilename(), exportConfigJson(config), "application/json");
      setResult(null);
    } catch (e) {
      failed(`Yedek indirilemedi: ${e}`);
    }
  };

  const restore = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    // Otherwise choosing the same file again would not count as a change.
    e.target.value = "";
    if (!file) return;
    // Checked before reading, so a huge file never gets into memory.
    if (file.size > MAX_BACKUP_BYTES) return failed("Dosya çok büyük (en fazla 256 KB).");
    setBusy(true);
    setResult(null);
    try {
      const parsed = parseConfigImport(await file.text(), config);
      if (!parsed.ok) failed(`Geri yüklenemedi: ${parsed.error}`);
      else if (await onSave(parsed.config)) setResult({ text: "Ayarlar yedekten geri yüklendi.", warnings: parsed.warnings, failed: false });
      else failed("Ayarlar kaydedilemedi, mevcut ayarların değişmedi.");
    } catch (err) {
      failed(`Dosya okunamadı: ${err}`);
    }
    setBusy(false);
  };

  return (
    <>
      <span className="text-muted">Yedekte parola, oturum veya token bulunmaz; yalnızca bu sayfadaki ayarlar, kilitli eşyalar ve engelli alıcı adları yer alır.</span>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={BTN} onClick={save}>Ayarları JSON İndir</button>
        <button type="button" className={BTN} disabled={busy} onClick={() => input.current?.click()}>Yedekten Geri Yükle</button>
        <input ref={input} type="file" accept=".json,application/json" className="hidden" aria-label="Ayar yedeği dosyası" onChange={restore} />
      </div>
      <span className="text-muted">Geri yükleme mevcut ayarların üzerine yazar ve hemen uygulanır. Dosyada olmayan ayarlar aynı kalır.</span>
      {result && (
        <div className={result.failed ? "text-danger" : "text-success"} role={result.failed ? "alert" : "status"}>
          {result.text}
          {result.warnings.length > 0 && (
            <ul className="mt-1 list-disc pl-4 text-warning">
              {result.warnings.map((warning, i) => <li key={i} className="break-words">{warning}</li>)}
            </ul>
          )}
        </div>
      )}
    </>
  );
}

function SellerSettings({ config, onSave, onTrimUiMemory }: {
  config: SellerConfig; onSave: SaveConfig; onTrimUiMemory?: () => void;
}) {
  const [draft, setDraft] = useState(() => numbers(config));
  // Values the backend clamped, or changed elsewhere, show up here again.
  useEffect(() => setDraft(numbers(config)), [JSON.stringify(numbers(config))]);

  const [thankYou, setThankYou] = useState(config.thankYouMessage);
  useEffect(() => setThankYou(config.thankYouMessage), [config.thankYouMessage]);
  const commitThankYou = () => {
    const value = thankYou.trim();
    setThankYou(value);
    if (value !== config.thankYouMessage) onSave({ ...config, thankYouMessage: value });
  };

  const savedTargets = config.autoBuy.targets.join(", ");
  const [targets, setTargets] = useState(savedTargets);
  useEffect(() => setTargets(savedTargets), [savedTargets]);
  const commitTargets = () => {
    const slugs = parseSlugs(targets).slice(0, 20);
    setTargets(slugs.join(", "));
    if (slugs.join(", ") !== savedTargets) onSave({ ...config, autoBuy: { ...config.autoBuy, targets: slugs } });
  };

  const [testError, setTestError] = useState<string | null>(null);
  // Sent as a real offer's event, so the sound and the card take the same path.
  const test = () => {
    setTestError(null);
    invoke<Offer>("seller_test_notification")
      .then(offer => emit(TAURI_EVENTS.OFFER_RECEIVED, offer))
      .catch(e => setTestError(String(e)));
  };

  const commit = ({ key, min, max, get, set }: NumberField) => {
    const n = Math.round(Number(draft[key]));
    if (!draft[key].trim() || !Number.isFinite(n)) return setDraft(numbers(config));
    const value = Math.min(max, Math.max(min, n));
    setDraft({ ...draft, [key]: String(value) });
    if (value !== get(config)) onSave(set(config, value));
  };

  const numberRow = (key: string) => {
    const field = NUMBERS.find(f => f.key === key)!;
    return (
      <label key={field.key} className="flex items-center gap-4">
        <span className="flex-1"><span className="font-semibold">{field.label}</span><br /><span className="text-muted">{field.hint}</span></span>
        <input type="number" min={field.min} max={field.max} value={draft[field.key]}
          onChange={e => setDraft({ ...draft, [field.key]: e.target.value })}
          onBlur={() => commit(field)}
          onKeyDown={e => e.key === "Enter" && e.currentTarget.blur()}
          className={`${INPUT} w-20 shrink-0 text-right tabular-nums`} />
      </label>
    );
  };

  const switchRow = (wanted: SwitchKey) => {
    const { key, label, hint } = SWITCHES.find(s => s.key === wanted)!;
    return (
      <label key={key} className="flex cursor-pointer items-center gap-4">
        <span className="flex-1"><span className="font-semibold">{label}</span><br /><span className="text-muted">{hint}</span></span>
        <input type="checkbox" checked={config[key]} onChange={e => onSave({ ...config, [key]: e.target.checked })} className="size-4 shrink-0 accent-orokin" />
      </label>
    );
  };

  function selectRow<K extends "missionStatusMode" | "autoCopyOffer">(
    key: K, label: string, hint: string, options: Record<SellerConfig[K], string>,
  ) {
    return (
      <label className="flex flex-col gap-1">
        <span><span className="font-semibold">{label}</span><br /><span className="text-muted">{hint}</span></span>
        <select value={config[key]} onChange={e => onSave({ ...config, [key]: e.target.value as SellerConfig[K] })} className={INPUT}>
          {(Object.entries(options) as [SellerConfig[K], string][]).map(([value, text]) => (
            <option key={value} value={value}>{text}</option>
          ))}
        </select>
      </label>
    );
  }

  return (
    <div className="flex flex-col gap-3 p-3 text-12">
      <div className="grid items-start gap-3 md:grid-cols-2 xl:grid-cols-3">
        <Group title="Satış Kuralları">
          {["maxListings", "minWeeklySales", "dailyTrades"].map(numberRow)}
          {(["keepUnbuiltSets", "sellSingles"] as const).map(switchRow)}
        </Group>
        <Group title="Fiyat & Dukat Stratejisi">
          <div className="flex flex-col gap-1">
            <span className="font-semibold">Satış stratejisi</span>
            <div className="flex flex-wrap gap-0.5 rounded-8 border border-border bg-background p-0.5" role="group" aria-label="Satış stratejisi">
              {(Object.keys(STRATEGIES) as Strategy[]).map(id => (
                <button key={id} type="button" aria-pressed={config.strategy === id} title={STRATEGIES[id].hint}
                  onClick={() => config.strategy !== id && onSave({ ...config, strategy: id })}
                  className={`flex-1 cursor-pointer rounded-6 px-2 py-1 font-bold transition-colors ${config.strategy === id
                    ? "bg-orokin text-background" : "text-muted hover:bg-white/6"}`}>
                  {STRATEGIES[id].label}
                </button>
              ))}
            </div>
            <span className="text-muted">{STRATEGIES[config.strategy].hint}</span>
          </div>
          {["minPrice", "risingMarginPct", "ducat-low", "ducat-mid", "ducat-high"].map(numberRow)}
        </Group>
        <Group title="Otomatik Alım (Auto-Buyer · Spread Flipper)">
          <label className="flex cursor-pointer items-center gap-4">
            <span className="flex-1"><span className="font-semibold">Kârlı eşyalara alım emri (WTB) aç</span><br />
              <span className="text-muted">Canlı modda herkesin göreceği alım emirleri açar; Deneme modunda yalnızca planı gösterir. Kapatınca, canlı moddaki ilk kararda botun alım emirleri kaldırılır.</span></span>
            <input type="checkbox" checked={config.autoBuy.enabled} className="size-4 shrink-0 accent-orokin"
              onChange={e => onSave({ ...config, autoBuy: { ...config.autoBuy, enabled: e.target.checked } })} />
          </label>
          {BUY_NUMBERS.map(f => numberRow(f.key))}
          <label className="flex flex-col gap-1">
            <span><span className="font-semibold">Hedef eşyalar (slug)</span><br />
              <span className="text-muted">Virgülle ayır, en çok 20. Boşsa bot çok satan prime, mod ve arcane'lerden kendisi seçer.</span></span>
            <input type="text" value={targets} placeholder="primed_flow, arcane_energize" spellCheck={false}
              onChange={e => setTargets(e.target.value)}
              onBlur={commitTargets}
              onKeyDown={e => e.key === "Enter" && e.currentTarget.blur()}
              className={INPUT} />
          </label>
          <p className="text-muted">Elle açtığın veya elle değiştirdiğin alım emirlerine bot asla dokunmaz. Oyundaki takası yine sen yaparsın.</p>
        </Group>
        <Group title="Otomasyon & Bildirim">
          {numberRow("cycleMinutes")}
          {switchRow("autoStatus")}
          {selectRow("missionStatusMode", "Görevde WFM Durumu",
            "Canlı modda, çevrimiçi durumunu yönetme açıkken geçerli. Durum 15 saniye sonra değişir.", MISSION_STATUS)}
          {selectRow("autoCopyOffer", "Alıcı Teklifinde Otomatik Pano",
            "Yalnızca kabul edilebilir tekliflerde. Görevdeyken “2 dk” mesajı kopyalanır. Oyuna tuş basmaz.", OFFER_COPY)}
          {(["autoCloseBuyOrders", "resumeOnStart", "autoCopyThankYou", "minimizeToTray", "soundAlerts", "flashTaskbar"] as const).map(switchRow)}
          <div className="flex flex-col items-start gap-1">
            <button type="button" className={BTN} onClick={test}>Test bildirimi gönder</button>
            <span className="text-muted">Örnek bir teklif gösterir. Parlamayı görmek için bastıktan sonra 3 saniye içinde başka pencereye geç.</span>
            {testError && <span className="text-danger" role="alert">{testError}</span>}
          </div>
          <label className="flex flex-col gap-1">
            <span><span className="font-semibold">Takas sonrası teşekkür kalıbı</span><br />
              <span className="text-muted">Takas bitince /w &lt;oyuncu&gt; ile başlayan kopyalanabilir mesaj üretilir. Boş bırakırsan kapalı.</span></span>
            <input type="text" maxLength={200} value={thankYou}
              onChange={e => setThankYou(e.target.value)}
              onBlur={commitThankYou}
              onKeyDown={e => e.key === "Enter" && e.currentTarget.blur()}
              className={INPUT} />
          </label>
          <MemoryPanel onTrimUiMemory={onTrimUiMemory} />
        </Group>
        <Group title="Sessiz Saatler & Lowball Kalkanı">
          {(() => {
            const q = config.quietHours ?? { enabled: false, startHour: 2, endHour: 9, muteSounds: true, goInvisible: true };
            const setQuiet = (part: Partial<typeof q>) => onSave({ ...config, quietHours: { ...q, ...part } });
            const blocked = config.blockedBuyers ?? [];
            const strikes = config.autoBlockLowballStrikes ?? 0;
            return (
              <>
                <label className="flex cursor-pointer items-center gap-4">
                  <span className="flex-1"><span className="font-semibold">Sessiz saatleri etkinleştir</span><br />
                    <span className="text-muted">Belirtilen saatlerde sesleri susturur ve/veya WFM'de görünmez olur (yerel saat).</span></span>
                  <input type="checkbox" checked={q.enabled} onChange={e => setQuiet({ enabled: e.target.checked })} className="size-4 shrink-0 accent-orokin" />
                </label>
                <div className="flex items-center gap-2">
                  <label className="flex flex-1 items-center justify-between gap-2">
                    <span className="font-semibold">Başlangıç</span>
                    <input type="number" min={0} max={23} value={q.startHour}
                      onChange={e => setQuiet({ startHour: Math.max(0, Math.min(23, Math.round(Number(e.target.value) || 0))) })}
                      className={`${INPUT} w-16 text-right tabular-nums`} />
                  </label>
                  <span className="text-muted">–</span>
                  <label className="flex flex-1 items-center justify-between gap-2">
                    <span className="font-semibold">Bitiş</span>
                    <input type="number" min={0} max={23} value={q.endHour}
                      onChange={e => setQuiet({ endHour: Math.max(0, Math.min(23, Math.round(Number(e.target.value) || 0))) })}
                      className={`${INPUT} w-16 text-right tabular-nums`} />
                  </label>
                </div>
                <label className="flex cursor-pointer items-center gap-4">
                  <span className="flex-1"><span className="font-semibold">Sessiz saatlerde sesleri sustur</span></span>
                  <input type="checkbox" checked={q.muteSounds} onChange={e => setQuiet({ muteSounds: e.target.checked })} className="size-4 shrink-0 accent-orokin" />
                </label>
                <label className="flex cursor-pointer items-center gap-4">
                  <span className="flex-1"><span className="font-semibold">Sessiz saatlerde WFM görünmez ol</span></span>
                  <input type="checkbox" checked={q.goInvisible} onChange={e => setQuiet({ goInvisible: e.target.checked })} className="size-4 shrink-0 accent-orokin" />
                </label>
                <label className="flex items-center gap-4 border-t border-border/50 pt-2">
                  <span className="flex-1"><span className="font-semibold">Otomatik lowball engelleme eşiği</span><br />
                    <span className="text-muted">0 = yalnızca uyarı rozeti; örn. 3 = 3 düşük teklifte otomatik kara liste.</span></span>
                  <input type="number" min={0} max={10} value={strikes}
                    onChange={e => onSave({ ...config, autoBlockLowballStrikes: Math.max(0, Math.min(10, Math.round(Number(e.target.value) || 0))) })}
                    className={`${INPUT} w-16 shrink-0 text-right tabular-nums`} />
                </label>
                <div className="flex flex-col gap-1">
                  <span className="font-semibold">Engelli alıcılar ({blocked.length})</span>
                  {blocked.length === 0 ? (
                    <span className="text-muted">Kara listede kimse yok. Teklif kartından tek tıkla ekleyebilirsin.</span>
                  ) : (
                    <ul className="flex max-h-28 flex-wrap gap-1 overflow-y-auto">
                      {blocked.map(name => (
                        <li key={name} className="flex items-center gap-1 rounded-full border border-border bg-background/70 px-2 py-0.5 text-11">
                          <span>{name}</span>
                          <button type="button" className="cursor-pointer text-muted hover:text-danger"
                            title={`${name} engelini kaldır`}
                            onClick={() => onSave({ ...config, blockedBuyers: blocked.filter(b => b !== name) })}>
                            ×
                          </button>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              </>
            );
          })()}
        </Group>
        <Group title="Son Takas Koruması & Günlük Hedef">
          <label className="flex cursor-pointer items-center gap-4">
            <span className="flex-1"><span className="font-semibold">Son takas haklarını pahalı eşyalara sakla</span><br />
              <span className="text-muted">Takas hakkın azalınca ucuz ilanlar kapatılır, hak yenilenince (UTC gece yarısı) yeniden açılır.</span></span>
            <input type="checkbox" checked={reserveOf(config).enabled} className="size-4 shrink-0 accent-orokin"
              onChange={e => onSave({ ...config, tradeReserve: { ...reserveOf(config), enabled: e.target.checked } })} />
          </label>
          {config.dailyTrades === 0 && (
            <span className="text-warning">Devreye girmesi için yukarıda Günlük takas sınırı (&gt;0) belirleyin.</span>
          )}
          {["reserve-reserveTrades", "reserve-minPrice", "dailyPlatGoal"].map(numberRow)}
          <label className="flex cursor-pointer items-center gap-4">
            <span className="flex-1"><span className="font-semibold">Hedefe ulaşınca WFM'de görünmez ol</span><br />
              <span className="text-muted">Canlı modda, çevrimiçi durumunu yönetme açıkken geçerli.</span></span>
            <input type="checkbox" checked={config.invisibleAtDailyGoal ?? false} className="size-4 shrink-0 accent-orokin"
              onChange={e => onSave({ ...config, invisibleAtDailyGoal: e.target.checked })} />
          </label>
        </Group>
        <Group title="Ayarları Yedekle / Geri Yükle">
          <BackupPanel config={config} onSave={onSave} />
        </Group>
      </div>
      <p className="text-muted">Kilitli eşya: {config.locked.length || "yok"}{config.locked.length > 0 && ". Kilidi Tutulan sekmesinden açabilirsin."}</p>
    </div>
  );
}

// Every new snapshot brings a new config object, so compare what is in it.
export default memo(SellerSettings, (a, b) =>
  a.onSave === b.onSave && a.onTrimUiMemory === b.onTrimUiMemory && JSON.stringify(a.config) === JSON.stringify(b.config));

function numbers(c: SellerConfig): Record<string, string> {
  return Object.fromEntries(NUMBERS.map(f => [f.key, String(f.get(c))]));
}
