import { useEffect, useRef } from "react";
import { createActiveInterval, type ActiveInterval } from "./activeInterval";

/**
 * Calls `run` every `ms` while `active`, and at once when `active` returns.
 * With `enabled` off there is no timer at all, and turning it on runs nothing early.
 */
export function useActiveInterval(run: () => void, ms: number, active: boolean, enabled = true) {
  const latest = useRef({ run, active });
  latest.current = { run, active };
  const interval = useRef<ActiveInterval | null>(null);
  useEffect(() => {
    if (!enabled) return;
    const created = createActiveInterval<number>({
      active: latest.current.active,
      ms,
      run: () => latest.current.run(),
      // Wrapped: the browser's timers must not be called as methods of this object.
      setInterval: (tick, every) => window.setInterval(tick, every),
      clearInterval: timer => window.clearInterval(timer),
    });
    interval.current = created;
    return () => created.dispose();
  }, [ms, enabled]);
  useEffect(() => interval.current?.update(active), [active]);
}
