// Remembers the answers of a request for a while, and no longer than that: an answer
// is let go when its time is up, not when somebody happens to ask again.

export interface RequestCacheDeps<T> {
  load: (key: string) => Promise<T>;
  /** From the answer on, not from the request: that one may have to wait its turn. */
  freshMs: number;
  /** The most answers kept at a time. */
  max: number;
  now: () => number;
  later: (run: () => void, ms: number) => void;
}

/** One request per key while it is under way or its answer is fresh. A failure is not remembered. */
export function createRequestCache<T>({ load, freshMs, max, now, later }: RequestCacheDeps<T>): (key: string) => Promise<T> {
  type Entry = { request: Promise<T>; until: number };
  const waiting = new Map<string, Entry>();
  /** Oldest answer first. */
  const answered = new Map<string, Entry>();
  const drop = (key: string, entry: Entry) => { if (answered.get(key) === entry) answered.delete(key); };

  return key => {
    const known = waiting.get(key) ?? answered.get(key);
    // Timers do not run while the computer sleeps, so the clock is asked as well.
    if (known && now() < known.until) return known.request;

    const entry: Entry = { request: load(key), until: Infinity };
    answered.delete(key);
    waiting.set(key, entry);
    entry.request.then(() => {
      waiting.delete(key);
      entry.until = now() + freshMs;
      answered.set(key, entry);
      for (const oldest of answered.keys()) {
        if (answered.size <= max) break;
        answered.delete(oldest);
      }
      later(() => drop(key, entry), freshMs);
    }, () => { waiting.delete(key); });
    return entry.request;
  };
}
