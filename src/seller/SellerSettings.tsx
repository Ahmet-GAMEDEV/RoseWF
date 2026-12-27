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
import { mergeDraft, type ConfigChange } from "./settingsDraft";
import { BTN } from "./tableTools";
import type { BuyConfig, MemoryInfo, MissionStatusMode, Offer, OfferAutoCopy, QuietHours, SellerConfig, Strategy, TradeReserve } from "./types";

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
  key: `ducat-${band}`, label: `Ducat threshold: ${range} (p)`, hint, min: 1, max: 500,
  get: c => c.ducatThresholds[band],
  set: (c, value) => ({ ...c, ducatThresholds: { ...c.ducatThresholds, [band]: value } }),
});

const buy = (key: Exclude<keyof BuyConfig, "enabled" | "targets">, label: string, hint: string, min: number, max: number): NumberField => ({
  key: `buy-${key}`, label, hint, min, max,
  get: c => c.autoBuy[key],
  set: (c, value) => ({ ...c, autoBuy: { ...c.autoBuy, [key]: value } }),
});
const BUY_NUMBERS: NumberField[] = [
  buy("maxBudget", "Total budget (p)", "The bot's open buy orders never add up to more than this.", 10, 100000),
  buy("maxOrders", "Max buy orders (WTB)", "How many buy orders are kept open at once.", 1, 10),
  buy("minProfit", "Min net profit (p)", "The expected sale price must beat the bid by at least this much.", 5, 500),
  buy("minMarginPct", "Min margin (%)", "Net profit relative to the bid.", 10, 80),
  buy("minWeeklySales", "Min weekly sales", "So that you can resell quickly what you buy.", 5, 500),
  buy("maxItemPrice", "Max item price (p)", "Never bids more than this on a single item.", 10, 5000),
];

const reserveOf = (c: SellerConfig): TradeReserve => c.tradeReserve ?? DEFAULT_TRADE_RESERVE;
const reserve = (key: "reserveTrades" | "minPrice", label: string, hint: string, min: number, max: number): NumberField => ({
  key: `reserve-${key}`, label, hint, min, max,
  get: c => reserveOf(c)[key],
  set: (c, value) => ({ ...c, tradeReserve: { ...reserveOf(c), [key]: value } }),
});

const quietOf = (c: SellerConfig): QuietHours =>
  c.quietHours ?? { enabled: false, startHour: 2, endHour: 9, muteSounds: true, goInvisible: true };
const quiet = (key: "startHour" | "endHour", label: string, hint: string): NumberField => ({
  key: `quiet-${key}`, label, hint, min: 0, max: 23,
  get: c => quietOf(c)[key],
  set: (c, value) => ({ ...c, quietHours: { ...quietOf(c), [key]: value } }),
});

const NUMBERS: NumberField[] = [
  ...BUY_NUMBERS,
  plain("maxListings", "Max open orders", "The rest wait in the queue and are listed as slots free up.", 1, 100),
  plain("minPrice", "Min price (p)", "Mods, Arcanes and Relics cheaper than this are not sold.", 1, 1000),
  plain("minWeeklySales", "Min weekly sales", "Items that sell less often sit for a long time, so they are skipped.", 0, 10000),
  plain("dailyTrades", "Daily trade limit", "Equal to your Mastery Rank. Goes invisible once used up. 0: no limit.", 0, 100),
  plain("cycleMinutes", "Decision interval (minutes)", "How often prices and inventory are checked again.", 5, 240),
  plain("risingMarginPct", "Rising price margin (%)", "Best-selling items with a rising price are listed higher for the first 48 hours. 0: off.", 0, 50),
  ducat("low", "15–25d", "Prime parts worth this many ducats sell for at least this price; cheaper ones are set aside for ducats."),
  ducat("mid", "45–65d", "Same rule, for mid-value parts."),
  ducat("high", "100d", "Same rule, for the most valuable parts."),
  reserve("reserveTrades", "Trades to reserve", "The reserve starts once you have this many trades or fewer left today.", 1, 20),
  reserve("minPrice", "Reserve minimum price (p)", "While the reserve is active, orders cheaper than this (Prime parts included) are closed.", 10, 5000),
  {
    key: "dailyPlatGoal", label: "Daily platinum goal (p)", hint: "Today's net earnings (UTC), purchases deducted. 0: off.", min: 0, max: 50000,
    get: c => c.dailyPlatGoal ?? 0,
    set: (c, value) => ({ ...c, dailyPlatGoal: value }),
  },
  quiet("startHour", "Start hour", "0–23, this hour included."),
  quiet("endHour", "End hour", "0–23, ends at this hour."),
  // Saved when the field is left, like every number: a 1 on the way to 10 would block buyers at once.
  {
    key: "lowballStrikes", label: "Automatic lowball block threshold",
    hint: "0 = warning badge only; e.g. 3 = blocked automatically after 3 lowball offers.", min: 0, max: 10,
    get: c => c.autoBlockLowballStrikes ?? 0,
    set: (c, value) => ({ ...c, autoBlockLowballStrikes: value }),
  },
];

const SWITCHES: { key: SwitchKey; label: string; hint: string }[] = [
  { key: "keepUnbuiltSets", label: "Keep parts of Primes I have not built", hint: "Sets aside one full set once at least half of it is collected." },
  { key: "sellSingles", label: "Also sell my only copy of mods and Arcanes", hint: "When off, you keep one of each." },
  { key: "autoStatus", label: "Manage my online status", hint: "“In Game” while Warframe is open, invisible while it is closed." },
  { key: "resumeOnStart", label: "Resume live selling when the app starts", hint: "Only if it was live when the app was closed." },
  { key: "autoCopyThankYou", label: "Copy a thank-you message automatically after a trade", hint: "Never sends key presses to the game; it only copies to the clipboard, and you send it with Ctrl+V + Enter." },
  { key: "minimizeToTray", label: "Minimize to the system tray when closing the window", hint: "The close button sends the app to the tray instead of quitting; right-click the tray icon to quit." },
  { key: "soundAlerts", label: "Play a sound for incoming whispers & offers", hint: "Plays a chime on incoming whispers and offers (lowball offers play a warning tone), plus a short chord when a trade completes." },
  { key: "flashTaskbar", label: "Flash the taskbar for incoming whispers & offers", hint: "Does not flash while the window is in front or in the tray." },
  { key: "autoCloseBuyOrders", label: "Close the WFM buy order automatically after a purchase", hint: "In Live mode, the buy order matching the item you bought (including ones you posted by hand) is closed or its quantity reduced." },
];

const MISSION_STATUS: Record<MissionStatusMode, string> = {
  off: "Off",
  online: "Online on missions, In Game in the Dojo",
  invisible: "Invisible on missions, In Game in the Dojo",
};
const OFFER_COPY: Record<OfferAutoCopy, string> = {
  off: "Off",
  invite: "Copy /invite for acceptable offers",
  reply: "Copy the reply for acceptable offers",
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
      setResult({ text: `Freed: ${formatMemoryMb(before.rssBytes)} → ${formatMemoryMb(after.rssBytes)}`, failed: false });
    } catch (e) {
      setResult({ text: `Could not free memory: ${e}`, failed: true });
    }
    setBusy(false);
  };

  const cached = (held: boolean | undefined) => (held == null ? "—" : held ? "in memory" : "empty");
  return (
    <div className="flex flex-col items-start gap-1 border-t border-border pt-3">
      <span className="font-semibold">Memory</span>
      <span className="text-muted">
        Main process: <strong className="tabular-nums text-foreground">{formatMemoryMb(info?.rssBytes)}</strong>
        {" "}· Game data: {cached(info?.holdingGameData)} · Item catalog: {cached(info?.holdingCatalog)}
      </span>
      <button type="button" className={BTN} disabled={busy} onClick={trim}>🧹 Free Memory</button>
      {result && <span className={result.failed ? "text-danger" : "text-success"} role={result.failed ? "alert" : "status"}>{result.text}</span>}
      <span className="text-muted">Freed automatically when minimized to the tray; selling and notifications keep running. The WebView2 processes that draw the window are not included in this number.</span>
    </div>
  );
}

/** Applies the change to the newest settings; resolves to whether the backend took them. */
type SaveConfig = (change: ConfigChange) => Promise<boolean>;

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
      failed(`Could not download the backup: ${e}`);
    }
  };

  const restore = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    // Otherwise choosing the same file again would not count as a change.
    e.target.value = "";
    if (!file) return;
    // Checked before reading, so a huge file never gets into memory.
    if (file.size > MAX_BACKUP_BYTES) return failed("The file is too large (256 KB at most).");
    setBusy(true);
    setResult(null);
    try {
      const parsed = parseConfigImport(await file.text(), config);
      if (!parsed.ok) failed(`Could not restore: ${parsed.error}`);
      else if (await onSave(() => parsed.config)) setResult({ text: "Settings restored from the backup.", warnings: parsed.warnings, failed: false });
      else failed("Could not save the settings; your current settings are unchanged.");
    } catch (err) {
      failed(`Could not read the file: ${err}`);
    }
    setBusy(false);
  };

  return (
    <>
      <span className="text-muted">The backup contains no password, session or token; only the settings on this page, locked items and the names of blocked buyers.</span>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={BTN} onClick={save}>Download Settings as JSON</button>
        <button type="button" className={BTN} disabled={busy} onClick={() => input.current?.click()}>Restore from Backup</button>
        <input ref={input} type="file" accept=".json,application/json" className="hidden" aria-label="Settings backup file" onChange={restore} />
      </div>
      <span className="text-muted">Restoring overwrites your current settings and applies at once. Settings missing from the file stay the same.</span>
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
  const shownNumbers = useRef(draft);
  useEffect(() => {
    const before = shownNumbers.current;
    const saved = shownNumbers.current = numbers(config);
    setDraft(now => mergeDraft(now, before, saved));
  }, [config]);

  const [thankYou, setThankYou] = useState(config.thankYouMessage);
  useEffect(() => setThankYou(config.thankYouMessage), [config.thankYouMessage]);
  const commitThankYou = () => {
    const value = thankYou.trim();
    setThankYou(value);
    if (value !== config.thankYouMessage) onSave(c => ({ ...c, thankYouMessage: value }));
  };

  const savedTargets = config.autoBuy.targets.join(", ");
  const [targets, setTargets] = useState(savedTargets);
  useEffect(() => setTargets(savedTargets), [savedTargets]);
  const commitTargets = () => {
    const slugs = parseSlugs(targets).slice(0, 20);
    setTargets(slugs.join(", "));
    if (slugs.join(", ") !== savedTargets) onSave(c => ({ ...c, autoBuy: { ...c.autoBuy, targets: slugs } }));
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
    const usable = draft[key].trim() !== "" && Number.isFinite(n);
    const value = usable ? Math.min(max, Math.max(min, n)) : get(config);
    setDraft(now => ({ ...now, [key]: String(value) }));
    if (value !== get(config)) onSave(c => set(c, value));
  };

  const numberRow = (key: string) => {
    const field = NUMBERS.find(f => f.key === key)!;
    return (
      <label key={field.key} className="flex items-center gap-4">
        <span className="flex-1"><span className="font-semibold">{field.label}</span><br /><span className="text-muted">{field.hint}</span></span>
        <input type="number" min={field.min} max={field.max} value={draft[field.key]}
          onChange={e => { const { value } = e.target; setDraft(now => ({ ...now, [field.key]: value })); }}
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
        <input type="checkbox" checked={config[key]} onChange={e => { const { checked } = e.target; onSave(c => ({ ...c, [key]: checked })); }} className="size-4 shrink-0 accent-orokin" />
      </label>
    );
  };

  function selectRow<K extends "missionStatusMode" | "autoCopyOffer">(
    key: K, label: string, hint: string, options: Record<SellerConfig[K], string>,
  ) {
    return (
      <label className="flex flex-col gap-1">
        <span><span className="font-semibold">{label}</span><br /><span className="text-muted">{hint}</span></span>
        <select value={config[key]} onChange={e => { const { value } = e.target; onSave(c => ({ ...c, [key]: value as SellerConfig[K] })); }} className={INPUT}>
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
        <Group title="Selling Rules">
          {["maxListings", "minWeeklySales", "dailyTrades"].map(numberRow)}
          {(["keepUnbuiltSets", "sellSingles"] as const).map(switchRow)}
        </Group>
        <Group title="Price & Ducat Strategy">
          <div className="flex flex-col gap-1">
            <span className="font-semibold">Selling strategy</span>
            <div className="flex flex-wrap gap-0.5 rounded-8 border border-border bg-background p-0.5" role="group" aria-label="Selling strategy">
              {(Object.keys(STRATEGIES) as Strategy[]).map(id => (
                <button key={id} type="button" aria-pressed={config.strategy === id} title={STRATEGIES[id].hint}
                  onClick={() => config.strategy !== id && onSave(c => ({ ...c, strategy: id }))}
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
        <Group title="Auto-Buyer (Spread Flipper)">
          <label className="flex cursor-pointer items-center gap-4">
            <span className="flex-1"><span className="font-semibold">Post buy orders (WTB) for profitable items</span><br />
              <span className="text-muted">In Live mode it posts buy orders everyone can see; in Trial mode it only shows the plan. When turned off, the bot's buy orders are removed at the next decision in Live mode.</span></span>
            <input type="checkbox" checked={config.autoBuy.enabled} className="size-4 shrink-0 accent-orokin"
              onChange={e => { const { checked } = e.target; onSave(c => ({ ...c, autoBuy: { ...c.autoBuy, enabled: checked } })); }} />
          </label>
          {BUY_NUMBERS.map(f => numberRow(f.key))}
          <label className="flex flex-col gap-1">
            <span><span className="font-semibold">Target items (slug)</span><br />
              <span className="text-muted">Separate with commas, 20 at most. If empty, the bot picks from best-selling Primes, mods and Arcanes.</span></span>
            <input type="text" value={targets} placeholder="primed_flow, arcane_energize" spellCheck={false}
              onChange={e => setTargets(e.target.value)}
              onBlur={commitTargets}
              onKeyDown={e => e.key === "Enter" && e.currentTarget.blur()}
              className={INPUT} />
          </label>
          <p className="text-muted">The bot never touches buy orders you posted or edited by hand. You still make the in-game trades yourself.</p>
        </Group>
        <Group title="Automation & Notifications">
          {numberRow("cycleMinutes")}
          {switchRow("autoStatus")}
          {selectRow("missionStatusMode", "WFM Status on Missions",
            "Applies in Live mode while managing your online status is on. The status changes after 15 seconds.", MISSION_STATUS)}
          {selectRow("autoCopyOffer", "Auto-Copy on Buyer Offers",
            "Acceptable offers only. On a mission, the “2 min” message is copied instead. Never sends key presses to the game.", OFFER_COPY)}
          {(["autoCloseBuyOrders", "resumeOnStart", "autoCopyThankYou", "minimizeToTray", "soundAlerts", "flashTaskbar"] as const).map(switchRow)}
          <div className="flex flex-col items-start gap-1">
            <button type="button" className={BTN} onClick={test}>Send a test notification</button>
            <span className="text-muted">Shows a sample offer. To see the taskbar flash, switch to another window within 3 seconds of pressing.</span>
            {testError && <span className="text-danger" role="alert">{testError}</span>}
          </div>
          <label className="flex flex-col gap-1">
            <span><span className="font-semibold">Thank-you template after a trade</span><br />
              <span className="text-muted">Creates a message starting with /w &lt;player&gt; to copy when a trade completes. Leave empty to turn it off.</span></span>
            <input type="text" maxLength={200} value={thankYou}
              onChange={e => setThankYou(e.target.value)}
              onBlur={commitThankYou}
              onKeyDown={e => e.key === "Enter" && e.currentTarget.blur()}
              className={INPUT} />
          </label>
          <MemoryPanel onTrimUiMemory={onTrimUiMemory} />
        </Group>
        <Group title="Quiet Hours & Lowball Shield">
          {(() => {
            const q = quietOf(config);
            const setQuiet = (part: Partial<QuietHours>) => onSave(c => ({ ...c, quietHours: { ...quietOf(c), ...part } }));
            const blocked = config.blockedBuyers ?? [];
            return (
              <>
                <label className="flex cursor-pointer items-center gap-4">
                  <span className="flex-1"><span className="font-semibold">Enable quiet hours</span><br />
                    <span className="text-muted">Mutes sounds and/or goes invisible on WFM during these hours (local time).</span></span>
                  <input type="checkbox" checked={q.enabled} onChange={e => setQuiet({ enabled: e.target.checked })} className="size-4 shrink-0 accent-orokin" />
                </label>
                {["quiet-startHour", "quiet-endHour"].map(numberRow)}
                <label className="flex cursor-pointer items-center gap-4">
                  <span className="flex-1"><span className="font-semibold">Mute sounds during quiet hours</span></span>
                  <input type="checkbox" checked={q.muteSounds} onChange={e => setQuiet({ muteSounds: e.target.checked })} className="size-4 shrink-0 accent-orokin" />
                </label>
                <label className="flex cursor-pointer items-center gap-4">
                  <span className="flex-1"><span className="font-semibold">Go invisible on WFM during quiet hours</span></span>
                  <input type="checkbox" checked={q.goInvisible} onChange={e => setQuiet({ goInvisible: e.target.checked })} className="size-4 shrink-0 accent-orokin" />
                </label>
                <div className="border-t border-border/50 pt-2">{numberRow("lowballStrikes")}</div>
                <div className="flex flex-col gap-1">
                  <span className="font-semibold">Blocked buyers ({blocked.length})</span>
                  {blocked.length === 0 ? (
                    <span className="text-muted">Nobody is blocked. You can block a buyer with one click in the Buyer Queue.</span>
                  ) : (
                    <ul className="flex max-h-28 flex-wrap gap-1 overflow-y-auto">
                      {blocked.map(name => (
                        <li key={name} className="flex items-center gap-1 rounded-full border border-border bg-background/70 px-2 py-0.5 text-11">
                          <span>{name}</span>
                          <button type="button" className="cursor-pointer text-muted hover:text-danger"
                            title={`Unblock ${name}`}
                            onClick={() => onSave(c => ({ ...c, blockedBuyers: (c.blockedBuyers ?? []).filter(b => b !== name) }))}>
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
        <Group title="Trade Reserve & Daily Goal">
          <label className="flex cursor-pointer items-center gap-4">
            <span className="flex-1"><span className="font-semibold">Save the last trades of the day for expensive items</span><br />
              <span className="text-muted">Cheap orders are closed when you are low on trades and reopened when they reset (midnight UTC).</span></span>
            <input type="checkbox" checked={reserveOf(config).enabled} className="size-4 shrink-0 accent-orokin"
              onChange={e => { const { checked } = e.target; onSave(c => ({ ...c, tradeReserve: { ...reserveOf(c), enabled: checked } })); }} />
          </label>
          {config.dailyTrades === 0 && (
            <span className="text-warning">Set a Daily trade limit (&gt;0) above for this to take effect.</span>
          )}
          {["reserve-reserveTrades", "reserve-minPrice", "dailyPlatGoal"].map(numberRow)}
          <label className="flex cursor-pointer items-center gap-4">
            <span className="flex-1"><span className="font-semibold">Go invisible on WFM once the goal is reached</span><br />
              <span className="text-muted">Applies in Live mode while managing your online status is on.</span></span>
            <input type="checkbox" checked={config.invisibleAtDailyGoal ?? false} className="size-4 shrink-0 accent-orokin"
              onChange={e => { const { checked } = e.target; onSave(c => ({ ...c, invisibleAtDailyGoal: checked })); }} />
          </label>
        </Group>
        <Group title="Back Up / Restore Settings">
          <BackupPanel config={config} onSave={onSave} />
        </Group>
      </div>
      <p className="text-muted">Locked items: {config.locked.length || "none"}{config.locked.length > 0 && ". You can unlock them in the Kept tab."}</p>
    </div>
  );
}

// Every new snapshot brings a new config object, so compare what is in it.
export default memo(SellerSettings, (a, b) =>
  a.onSave === b.onSave && a.onTrimUiMemory === b.onTrimUiMemory && JSON.stringify(a.config) === JSON.stringify(b.config));

function numbers(c: SellerConfig): Record<string, string> {
  return Object.fromEntries(NUMBERS.map(f => [f.key, String(f.get(c))]));
}
