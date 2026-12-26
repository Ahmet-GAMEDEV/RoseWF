import { useEffect, useRef } from "react";
import { createIdleEvictor, type IdleEvictor } from "./memoryGuard";

/** Calls `onEvict` once the state it guards has been out of use for a while. */
export function useIdleEvictor(active: boolean, hidden: boolean, onEvict: () => void) {
  const latest = useRef({ active, hidden, onEvict });
  latest.current = { active, hidden, onEvict };
  const evictor = useRef<IdleEvictor | null>(null);
  useEffect(() => {
    const created = createIdleEvictor<number>({
      active: latest.current.active,
      hidden: latest.current.hidden,
      onEvict: () => latest.current.onEvict(),
      // Wrapped: the browser's timers must not be called as methods of this object.
      setTimeout: (run, ms) => window.setTimeout(run, ms),
      clearTimeout: timer => window.clearTimeout(timer),
    });
    evictor.current = created;
    return () => created.dispose();
  }, []);
  useEffect(() => evictor.current?.update({ active, hidden }), [active, hidden]);
}
