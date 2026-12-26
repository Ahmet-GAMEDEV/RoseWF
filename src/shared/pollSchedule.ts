// When the app asks the backend for its state: often while the window is on
// screen, seldom while nobody can see it, and at once when it comes back.

export const POLL_MS = 2000;
/** While nobody can see the window. Sounds and toasts arrive as events, not by polling. */
export const HIDDEN_POLL_MS = 15000;

export interface PollDeps<Timer> {
  refresh: () => void;
  isHidden: () => boolean;
  setInterval: (run: () => void, ms: number) => Timer;
  clearInterval: (timer: Timer) => void;
  /** Calls `changed` on every visibility change; returns how to stop that. */
  onVisibilityChange: (changed: () => void) => () => void;
}

/** Refreshes now and then on a timer. Returns a function that stops it all. */
export function createPollSchedule<Timer>(deps: PollDeps<Timer>): () => void {
  let timer: Timer;
  const start = () => {
    timer = deps.setInterval(deps.refresh, deps.isHidden() ? HIDDEN_POLL_MS : POLL_MS);
  };
  deps.refresh();
  start();
  const unsubscribe = deps.onVisibilityChange(() => {
    deps.clearInterval(timer);
    if (!deps.isHidden()) deps.refresh();
    start();
  });
  return () => {
    deps.clearInterval(timer);
    unsubscribe();
  };
}
