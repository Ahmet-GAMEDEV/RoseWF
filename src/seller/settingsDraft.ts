// Keeping quick successive settings changes apart: no JSX, so `node --test` can load it.
import type { SellerConfig } from "./types";

export type ConfigChange = (config: SellerConfig) => SellerConfig;

/**
 * The newest settings known: the backend's, or the ones just sent to it. A change
 * made before the backend's answer is on screen (leaving a number field by
 * clicking a switch) would otherwise be built on the old ones and undo the first.
 */
export function createConfigTracker(initial: SellerConfig) {
  let confirmed = initial;
  let confirmedText = JSON.stringify(initial);
  let latest = initial;
  return {
    /** A snapshot arrived. One that says nothing new may be older than what was sent. */
    observe(config: SellerConfig) {
      const text = JSON.stringify(config);
      if (text === confirmedText) return;
      confirmed = latest = config;
      confirmedText = text;
    },
    apply(change: ConfigChange): SellerConfig {
      latest = change(latest);
      return latest;
    },
    /** The backend refused what was sent. */
    reject() {
      latest = confirmed;
    },
  };
}

type Draft = Record<string, string>;

/** Takes over the saved values that changed and leaves alone what is being typed elsewhere. */
export function mergeDraft(draft: Draft, before: Draft, saved: Draft): Draft {
  const changed = Object.entries(saved).filter(([key, value]) => before[key] !== value);
  return changed.length ? { ...draft, ...Object.fromEntries(changed) } : draft;
}
