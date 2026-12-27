import { useCallback, useEffect, useRef, useState } from "react";
import { createFlash } from "./flash";

/** `[shown, show]`: `shown` is what was last passed to `show`, and null again after `ms`. */
export function useFlash<T extends string | true>(ms: number): [T | null, (value: T) => void] {
  const [shown, setShown] = useState<T | null>(null);
  const flash = useRef<{ show: (value: T) => void } | null>(null);
  useEffect(() => {
    const created = createFlash<T, number>({
      ms,
      set: setShown,
      // Wrapped: the browser's timers must not be called as methods of this object.
      setTimeout: (run, wait) => window.setTimeout(run, wait),
      clearTimeout: timer => window.clearTimeout(timer),
    });
    flash.current = created;
    return () => created.dispose();
  }, [ms]);
  return [shown, useCallback((value: T) => flash.current?.show(value), [])];
}
