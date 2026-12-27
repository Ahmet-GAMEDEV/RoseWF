// Lets go of heavy screen state nobody is looking at: a while after its tab was
// left, and sooner once the window is out of sight.

export const IDLE_EVICT_MS = 120_000;
export const HIDDEN_EVICT_MS = 15_000;

export interface IdleState {
  /** The state is in use and has to stay. */
  active: boolean;
  /** Nobody can see the window. */
  hidden: boolean;
}

export interface IdleEvictorDeps<Timer> extends IdleState {
  idleMs?: number;
  hiddenMs?: number;
  onEvict: () => void;
  setTimeout: (run: () => void, ms: number) => Timer;
  clearTimeout: (timer: Timer) => void;
}

export interface IdleEvictor {
  /** Restarts the wait if something changed; repeating the same state does not. */
  update: (next: IdleState) => void;
  dispose: () => void;
}

export function createIdleEvictor<Timer>(deps: IdleEvictorDeps<Timer>): IdleEvictor {
  const { idleMs = IDLE_EVICT_MS, hiddenMs = HIDDEN_EVICT_MS } = deps;
  let { active, hidden } = deps;
  let pending: { timer: Timer } | null = null;
  let disposed = false;

  const cancel = () => {
    if (pending) deps.clearTimeout(pending.timer);
    pending = null;
  };
  const schedule = () => {
    cancel();
    if (active) return;
    const evict = () => {
      pending = null;
      deps.onEvict();
    };
    pending = { timer: deps.setTimeout(evict, hidden ? hiddenMs : idleMs) };
  };
  schedule();

  return {
    update: next => {
      if (disposed || (next.active === active && next.hidden === hidden)) return;
      ({ active, hidden } = next);
      schedule();
    },
    dispose: () => {
      disposed = true;
      cancel();
    },
  };
}

const MEGABYTES = new Intl.NumberFormat("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/** "14.6 MB", or a dash when the size is unknown. */
export function formatMemoryMb(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return "—";
  return `${MEGABYTES.format(bytes / (1024 * 1024))} MB`;
}
