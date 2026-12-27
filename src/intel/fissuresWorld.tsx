// The thirteenth template of the market guide: which open fissure to run now, and the open-world cycles.
import { createContext, memo, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Empty, Kpi, Panel } from "../seller/cards";
import { ItemName, type InspectedItem } from "../seller/lines";
import { BTN } from "../seller/tableTools";
import { useActiveInterval } from "../shared/useActiveInterval";
import { useWindowActive } from "../shared/useWindowActive";
import {
  bestFissureNow, formatRemaining, matchFissuresWithRelics, remainingSeconds,
  type FissureMatchOptions, type FissureSpeedTag, type FissureValueMode, type LiveFissure, type LiveWorldState,
  type MatchedFissure, type MatchedRelicPick, type SteelPathFilter, type WorldCycle,
} from "./fissureMatch";
import { counted } from "./helpers";
import { Segments, Select } from "./templates";
import type { RelicAdvisorRow } from "./types";

type Inspect = (item: InspectedItem) => void;

const REFRESH_MS = 120_000;
const COLUMNS = "grid grid-cols-[minmax(12rem,1.5fr)_8.5rem_6.5rem_5rem_6.5rem_minmax(17rem,2.4fr)] items-center gap-x-2 px-2";

const CYCLES: [string, string][] = [
  ["cetus", "Cetus / Eidolon"], ["vallis", "Orb Vallis"], ["cambion", "Cambion Drift"], ["zariman", "Zariman"],
];

const STATE_TONES: Record<string, string> = {
  day: "text-state-warm", night: "text-state-cool", warm: "text-state-warm", cold: "text-state-cool",
  fass: "text-state-fass", vome: "text-state-cool", grineer: "text-danger", corpus: "text-info",
};

const TIERS = ["Lith", "Meso", "Neo", "Axi", "Requiem", "Omnia"];
const TIER_TONES: Record<string, string> = {
  lith: "text-rarity-bronze", meso: "text-rarity-silver", neo: "text-rarity-gold",
  axi: "text-orokin-bright", requiem: "text-danger", omnia: "text-state-void",
};

const SPEEDS: Record<FissureSpeedTag, [string, string]> = {
  fast: ["⚡ Fast", "text-success"],
  medium: ["Medium", "text-info"],
  slow: ["Slow", "text-warning"],
};

const decimal = (n: number) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const perRun = (n: number, mode: FissureValueMode) => `${decimal(n)}${mode === "ducats" ? " ducats" : "p"}`;
const rateUnit = (mode: FissureValueMode) => (mode === "ducats" ? "d/h" : "p/h");
const rateTone = (mode: FissureValueMode) => (mode === "ducats" ? "text-ducat" : "text-orokin-bright");
const perHour = (n: number) => (n > 0 ? Math.round(n).toLocaleString("en-US") : "—");

function clock(iso: string | null): string | undefined {
  const at = iso == null ? NaN : Date.parse(iso);
  return Number.isFinite(at) ? new Date(at).toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit" }) : undefined;
}
const endsAt = (iso: string | null) => {
  const time = clock(iso);
  return time && `Ends at ${time}`;
};

/** Fissures drop out of the list in their last second. */
const isOver = (expiry: string | null, nowMs: number) => (remainingSeconds(expiry, nowMs) ?? 1) <= 0;

/** Changes only when a fissure ends, so that the matching does not run on every tick of the clock. */
function lastEnded(fissures: LiveFissure[], nowMs: number): number {
  return fissures.reduce((last, f) => (isOver(f.expiry, nowMs) ? Math.max(last, Date.parse(f.expiry!)) : last), 0);
}

function Check({ checked, disabled, title, onChange, children }: {
  checked: boolean; disabled?: boolean; title?: string; onChange: (v: boolean) => void; children: string;
}) {
  return (
    <label className="flex items-center gap-1 text-12" title={title}>
      <input type="checkbox" checked={checked} disabled={disabled} onChange={e => onChange(e.target.checked)} />
      {children}
    </label>
  );
}

function CycleCard({ name, cycle, nowMs }: { name: string; cycle: WorldCycle | undefined; nowMs: number }) {
  if (!cycle) return <Kpi label={name} value="—" tone="text-muted" note="no data" />;
  const over = isOver(cycle.expiry, nowMs);
  // Once the clock has passed the end, the state is no longer the one shown.
  const bonus = cycle.is_bonus && !over;
  return (
    <div className={bonus ? "rounded-10 bg-orokin/10 shadow-lg shadow-orokin/25 ring-2 ring-orokin" : ""}>
      <Kpi label={bonus ? `★ ${cycle.name}` : cycle.name} value={cycle.state_label} title={endsAt(cycle.expiry)}
        tone={over ? "text-muted" : bonus ? "text-orokin-bright" : STATE_TONES[cycle.state]}
        note={over ? "cycle changed, waiting for new data" : (
          <>Time left: <b className="text-foreground tabular-nums">{formatRemaining(remainingSeconds(cycle.expiry, nowMs))}</b></>
        )} />
    </div>
  );
}

function Cycles({ cycles, nowMs }: { cycles: WorldCycle[]; nowMs: number }) {
  const extra = cycles.filter(c => !CYCLES.some(([id]) => id === c.id));
  return (
    <Panel title="Live World Cycles" hint="gold frame: a good time to play">
      <div className="grid grid-cols-2 gap-2 min-[980px]:grid-cols-4">
        {CYCLES.map(([id, name]) => <CycleCard key={id} name={name} cycle={cycles.find(c => c.id === id)} nowMs={nowMs} />)}
        {extra.map(c => <CycleCard key={c.id} name={c.name} cycle={c} nowMs={nowMs} />)}
      </div>
    </Panel>
  );
}

function FissureBadges({ fissure }: { fissure: LiveFissure }) {
  return (
    <>
      <span className={`orokin-badge ${TIER_TONES[fissure.tier.toLowerCase()] ?? "text-muted"}`}>{fissure.tier}</span>
      {fissure.is_hard && <span className="orokin-badge text-danger" title="Steel Path">Steel Path</span>}
      {fissure.is_storm && <span className="orokin-badge text-info" title="Railjack Void Storm">Railjack</span>}
    </>
  );
}

/** Relics are traded per refinement; the unrefined one has the deepest order book. */
function RelicName({ relic, onInspect }: { relic: RelicAdvisorRow; onInspect: Inspect }) {
  return <ItemName item={{ slug: relic.slug, name: `${relic.name} Relic`, subtype: "intact" }} onInspect={onInspect} />;
}

function noPickReason({ ownedMatchCount, usedCatalogFallback }: MatchedFissure, onlyOwned: boolean): string {
  if (ownedMatchCount > 0) return "The value of your relics is unknown.";
  if (onlyOwned) return "You own no relics of this era.";
  return usedCatalogFallback ? "Relic values for this era are unknown." : "No relic data for this era.";
}

const RelicChips = memo(function RelicChips({ picks, mode, onInspect }: {
  picks: MatchedRelicPick[]; mode: FissureValueMode; onInspect: Inspect;
}) {
  return (
    <span className="flex flex-wrap gap-1">
      {picks.map(({ relic, valuePerRun, ownedTotal }) => (
        <span key={relic.name} className={`inline-flex items-center gap-1 rounded-6 border px-1.5 py-0.5 text-11 ${ownedTotal > 0
          ? "border-owned/40 bg-owned/8" : "border-dashed border-border"}`}>
          <RelicName relic={relic} onInspect={onInspect} />
          <span className={mode === "ducats" ? "text-ducat" : "text-price-platinum"}>{perRun(valuePerRun, mode)}</span>
          {ownedTotal > 0
            ? <b className="text-owned" title="Copies in your inventory">×{ownedTotal}</b>
            : <span className="text-muted" title="Not in your inventory; suggested from all relics">not owned</span>}
        </span>
      ))}
    </span>
  );
});

function Hero({ best, mode, onlyOwned, nowMs, onInspect }: {
  best: MatchedFissure; mode: FissureValueMode; onlyOwned: boolean; nowMs: number; onInspect: Inspect;
}) {
  const { fissure, topRelics: [pick] } = best;
  return (
    <section className="orokin-card flex flex-wrap items-center gap-x-6 gap-y-2 border-orokin/50 p-3" aria-label="Best Fissure Right Now">
      <div className="min-w-0 flex-1">
        <div className="orokin-eyebrow">{pick ? "Most Profitable Fissure Right Now" : "Fastest Fissure Right Now"}</div>
        <div className="mt-1 flex flex-wrap items-center gap-1.5">
          <span className="text-18 font-bold text-orokin-bright">{fissure.mission_type}</span>
          <span className="text-13 font-semibold">{fissure.node}</span>
          <FissureBadges fissure={fissure} />
        </div>
        <div className="mt-1 flex flex-wrap items-center gap-1.5 text-12">
          {pick ? (
            <>
              <span className="text-muted">Best relic:</span>
              <RelicName relic={pick.relic} onInspect={onInspect} />
              {pick.ownedTotal > 0
                ? <span className="orokin-badge text-owned" title={`Relics you own that fit this fissure: ${best.ownedMatchCount}`}>owned ×{pick.ownedTotal}</span>
                : <span className="orokin-badge text-muted">not owned</span>}
            </>
          ) : <span className="text-muted">{noPickReason(best, onlyOwned)}</span>}
        </div>
      </div>
      <div className="text-right tabular-nums">
        <div className={`text-22 font-bold leading-1.25 ${rateTone(mode)}`}>
          {perHour(best.estPerHour)} <span className="text-13">{rateUnit(mode)}</span>
        </div>
        <div className="text-11 text-muted" title={endsAt(fissure.expiry)}>
          {pick && `${perRun(best.bestValuePerRun, mode)} / run · `}~{decimal(fissure.est_minutes)}m
          {" · "}Time left: <b className="text-foreground">{formatRemaining(remainingSeconds(fissure.expiry, nowMs))}</b>
        </div>
      </div>
    </section>
  );
}

/** The time of the table: of a row only this cell is drawn again every second. */
const Now = createContext(0);

function TimeLeftCell({ expiry, title }: { expiry: string | null; title?: string }) {
  const left = remainingSeconds(expiry, useContext(Now));
  return (
    <span role="cell" title={title} className={`text-right ${left !== null && left < 300 ? "font-semibold text-warning" : ""}`}>{formatRemaining(left)}</span>
  );
}

const Row = memo(function Row({ row, mode, onlyOwned, onInspect }: {
  row: MatchedFissure; mode: FissureValueMode; onlyOwned: boolean; onInspect: Inspect;
}) {
  const { fissure } = row;
  const [speed, tone] = SPEEDS[fissure.speed_tag] ?? SPEEDS.medium;
  return (
    <div role="row" className={`${COLUMNS} border-t border-border/40 py-1.5 hover:bg-white/5`}>
      <span role="cell">
        <span className="font-semibold">{fissure.mission_type}</span>
        <span className="block text-11 text-muted">{fissure.node}{fissure.enemy && ` · ${fissure.enemy}`}</span>
      </span>
      <span role="cell" className="flex flex-wrap gap-1"><FissureBadges fissure={fissure} /></span>
      <span role="cell">
        <span className={`orokin-badge whitespace-nowrap ${tone}`}>{speed}</span>
        <span className="block text-10 text-muted">~{decimal(fissure.est_minutes)}m</span>
      </span>
      <TimeLeftCell expiry={fissure.expiry} title={endsAt(fissure.expiry)} />
      <span role="cell" className={`text-right font-bold ${rateTone(mode)}`}>
        {perHour(row.estPerHour)}
        {row.estPerHour > 0 && <span className="block text-10 font-normal text-muted">{rateUnit(mode)}</span>}
      </span>
      <span role="cell">
        {row.topRelics.length > 0
          ? <RelicChips picks={row.topRelics} mode={mode} onInspect={onInspect} />
          : <span className="text-11 text-muted">{noPickReason(row, onlyOwned)}</span>}
      </span>
    </div>
  );
});

/** Asks for the live state when mounted: until the template is opened there is no request. */
export function FissuresWorldTemplate({ relics, onInspect, visible = true }: {
  relics: RelicAdvisorRow[]; onInspect: Inspect; visible?: boolean;
}) {
  const [world, setWorld] = useState<LiveWorldState | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState(Date.now);
  const [filter, setFilter] = useState<Omit<FissureMatchOptions, "nowMs">>(
    { onlyOwned: false, mode: "radshare", includeStorm: true, steelPath: "all", tier: "all" });
  const active = useWindowActive() && visible;
  // Only the newest request may answer.
  const latest = useRef(0);
  const pending = useRef(false);

  const load = useCallback((forceRefresh: boolean) => {
    const id = ++latest.current;
    pending.current = true;
    setLoading(true);
    invoke<LiveWorldState>("live_world_load", { forceRefresh })
      .then(next => {
        if (id !== latest.current) return;
        setWorld(next);
        setError(null);
        setNowMs(Date.now());
      })
      .catch(e => { if (id === latest.current) setError(String(e)); })
      .finally(() => {
        if (id !== latest.current) return;
        pending.current = false;
        setLoading(false);
      });
  }, []);
  useEffect(() => load(false), [load]);
  // Not forced: this also runs each time the player returns to the page, and the backend's
  // cache keeps that cheap. It must not replace a forced refresh under way either.
  useActiveInterval(() => { if (!pending.current) load(false); }, REFRESH_MS, active);
  useActiveInterval(() => setNowMs(Date.now()), 1000, active, world !== null);

  const ownsAny = useMemo(() => relics.some(r => r.owned.total > 0), [relics]);
  // A refresh may leave nothing owned, and the disabled box could not be unticked.
  const onlyOwned = filter.onlyOwned && ownsAny;
  const { mode } = filter;
  const fissures = world?.fissures;
  const matchedAt = lastEnded(fissures ?? [], nowMs);
  const matched = useMemo(() => matchFissuresWithRelics(fissures ?? [], relics, { ...filter, onlyOwned, nowMs: matchedAt }),
    [fissures, relics, filter, onlyOwned, matchedAt]);
  const best = bestFissureNow(matched);
  const change = (part: Partial<typeof filter>) => setFilter({ ...filter, ...part });
  const updated = clock(world?.fetched_at ?? null);
  const anyOpen = fissures?.some(f => !isOver(f.expiry, nowMs)) ?? false;

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-11 text-muted">Live Void Fissures and world cycles · refreshes every 2 minutes</span>
        <span className="ml-auto flex items-center gap-2">
          {loading && <span className="text-11 text-muted" role="status">Loading…</span>}
          {updated && <span className="orokin-badge text-void-teal">Updated: {updated}</span>}
          <button className={BTN} disabled={loading} onClick={() => load(true)}>Refresh</button>
        </span>
      </div>

      {error && (
        <div role="alert" className="rounded-6 border border-danger/40 bg-danger/10 px-3 py-1.5 text-12 text-danger">
          Could not load the live world state{world && "; showing the last data received"}: {error}
        </div>
      )}
      {world && world.notes.length > 0 && (
        <ul className="rounded-6 border border-warning/40 bg-warning/10 px-3 py-1.5 text-11 text-warning">
          {world.notes.map(note => <li key={note}>{note}</li>)}
        </ul>
      )}

      {!world ? (
        <Panel title="Live Fissures & World Cycles">
          <Empty>{loading ? "Loading live fissures and world cycles…" : "No live data; press Refresh to try again."}</Empty>
        </Panel>
      ) : (
        <>
          <Cycles cycles={world.cycles} nowMs={nowMs} />
          {best && <Hero best={best} mode={mode} onlyOwned={onlyOwned} nowMs={nowMs} onInspect={onInspect} />}

          <Panel title="Active Fissures" hint={`${counted(matched.length, "fissure")} · relic value ÷ estimated time`}>
            <div className="mb-2 flex flex-wrap items-center gap-2">
              <Segments<FissureValueMode> value={mode} onChange={next => change({ mode: next })} label="Mode"
                options={[["radshare", "4-Player Radshare"], ["soloIntact", "Solo Intact"], ["ducats", "Ducats"]]} />
              <Segments<SteelPathFilter> value={filter.steelPath} onChange={steelPath => change({ steelPath })} label="Difficulty"
                options={[["all", "All"], ["normal", "Normal"], ["sp", "Steel Path"]]} />
              <Select value={filter.tier} onChange={tier => change({ tier })} label="Era"
                options={[["all", "All eras"], ...TIERS.map((t): [string, string] => [t, t])]} />
              <Check checked={filter.includeStorm} onChange={includeStorm => change({ includeStorm })}>Railjack Storm</Check>
              <Check checked={onlyOwned} disabled={!ownsAny} onChange={value => change({ onlyOwned: value })}
                title={ownsAny ? undefined : "No relics found in the FrameForge inventory cache"}>My Inventory Only</Check>
            </div>

            {relics.length > 0 && !ownsAny && (
              <p className="mb-2 text-11 text-muted">No relics found in your inventory; suggestions are drawn from all relics.</p>
            )}

            {matched.length === 0 ? (
              <Empty>{anyOpen ? "No active fissures match these filters." : "No active fissures right now; press Refresh to try again."}</Empty>
            ) : (
              <div className="overflow-x-auto">
                <div role="table" aria-label="Active fissures" className="min-w-220 text-12 tabular-nums">
                  <div role="row" className={`${COLUMNS} py-1.5 text-11 font-semibold text-muted`}>
                    <span role="columnheader">Mission</span>
                    <span role="columnheader">Era</span>
                    <span role="columnheader">Speed</span>
                    <span role="columnheader" className="text-right" title="Minutes and seconds under an hour, otherwise hours and minutes">Time Left</span>
                    <span role="columnheader" className="text-right" title="Value per run of the best relic ÷ estimated mission time">
                      {mode === "ducats" ? "Ducats / Hour" : "Plat / Hour"}
                    </span>
                    <span role="columnheader">Best Relics</span>
                  </div>
                  <Now value={nowMs}>
                    {matched.map(row => (
                      <Row key={row.fissure.id} row={row} mode={mode} onlyOwned={onlyOwned} onInspect={onInspect} />
                    ))}
                  </Now>
                </div>
              </div>
            )}
            <p className="mt-2 text-10 text-muted">
              Times are estimates; values are averages over many openings and do not include loading or selling time.
              {mode === "radshare" && " Radshare assumes four players open the same Radiant relic; void trace cost is not included."}
            </p>
          </Panel>
        </>
      )}
    </div>
  );
}
