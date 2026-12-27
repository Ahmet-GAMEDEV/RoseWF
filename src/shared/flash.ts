// A value shown for a moment, such as "✓ Kopyalandı": no React, so `node --test` can load it.

export interface FlashDeps<T, Timer> {
  ms: number;
  set: (value: T | null) => void;
  setTimeout: (run: () => void, ms: number) => Timer;
  clearTimeout: (timer: Timer) => void;
}

/** Each `show` gets the full time: the timer of an earlier one never cuts it short. */
export function createFlash<T, Timer>(deps: FlashDeps<T, Timer>) {
  let pending: { timer: Timer } | null = null;
  let disposed = false;
  const cancel = () => {
    if (pending) deps.clearTimeout(pending.timer);
    pending = null;
  };
  return {
    show: (value: T) => {
      // The clipboard may answer after the view is gone.
      if (disposed) return;
      cancel();
      deps.set(value);
      const clear = () => {
        pending = null;
        deps.set(null);
      };
      pending = { timer: deps.setTimeout(clear, deps.ms) };
    },
    dispose: () => {
      disposed = true;
      cancel();
    },
  };
}
