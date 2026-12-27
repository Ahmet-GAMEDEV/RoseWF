// A repeating timer that does not exist while nobody needs it: no wakeups in the
// tray, and one catch-up run the moment the window is back.

export interface ActiveIntervalDeps<Timer> {
  active: boolean;
  ms: number;
  run: () => void;
  setInterval: (run: () => void, ms: number) => Timer;
  clearInterval: (timer: Timer) => void;
}

export interface ActiveInterval {
  /** Stops or resumes the timer; repeating the same state changes nothing. */
  update: (active: boolean) => void;
  dispose: () => void;
}

/** The first run is one interval away: whoever starts this has fresh data already. */
export function createActiveInterval<Timer>(deps: ActiveIntervalDeps<Timer>): ActiveInterval {
  let { active } = deps;
  let pending: { timer: Timer } | null = null;
  let disposed = false;

  const stop = () => {
    if (pending) deps.clearInterval(pending.timer);
    pending = null;
  };
  const start = () => { pending = { timer: deps.setInterval(deps.run, deps.ms) }; };
  if (active) start();

  return {
    update: next => {
      if (disposed || next === active) return;
      active = next;
      if (!active) return stop();
      deps.run();
      start();
    },
    dispose: () => {
      disposed = true;
      stop();
    },
  };
}
