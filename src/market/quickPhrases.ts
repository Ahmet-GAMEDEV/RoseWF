// Quick in-game chat phrases. Only ever copied; the player pastes them.
// No JSX, so `node --test` can load it.
import { cleanSingleLine } from "../seller/format.ts";

export interface QuickPhrase {
  id: string;
  label: string;
  template: string;
}

export const QUICK_PHRASES_STORAGE_KEY = "ff_quick_phrases";
export const MAX_QUICK_PHRASES = 12;

export const DEFAULT_QUICK_PHRASES: readonly QuickPhrase[] = [
  { id: "dojo", label: "Dojo", template: "/w {player} Hi! Inviting you to my dojo now." },
  { id: "busy", label: "2 min", template: "/w {player} Hi! In a mission right now, 2 min please." },
  { id: "out", label: "Out of trades", template: "/w {player} Sorry, out of daily trades for today!" },
  { id: "ty", label: "Thanks", template: "/w {player} Ty, have a great day!" },
];

/** The phrase as one chat line. Without a player it is a plain message, not a whisper. */
export function formatQuickPhrase(template: string, player: string | null | undefined): string {
  const name = cleanSingleLine(player ?? "");
  const text = cleanSingleLine(template);
  // A replacer function, so a "$&" in the name stays literal.
  if (name) return text.replace(/\{player\}/gi, () => name);
  return text
    .replace(/^\/w\s+\{player\}/i, "")
    .replace(/\s*\{player\}/gi, "")
    .replace(/^[\s,]+/, "")
    .trimEnd();
}

const defaults = (): QuickPhrase[] => DEFAULT_QUICK_PHRASES.map(p => ({ ...p }));

/** The saved phrases. Unusable entries are dropped; with none left, the defaults come back. */
export function parseQuickPhrases(raw: string | null): QuickPhrase[] {
  let saved: unknown;
  try {
    saved = JSON.parse(raw ?? "");
  } catch {
    return defaults();
  }
  if (!Array.isArray(saved)) return defaults();

  const phrases: QuickPhrase[] = [];
  const ids = new Set<string>();
  for (const entry of saved as unknown[]) {
    if (phrases.length === MAX_QUICK_PHRASES) break;
    if (typeof entry !== "object" || entry === null) continue;
    const { id: savedId, label: savedLabel, template: savedTemplate } = entry as Record<string, unknown>;
    if (typeof savedLabel !== "string" || typeof savedTemplate !== "string") continue;
    const label = cleanSingleLine(savedLabel);
    const template = cleanSingleLine(savedTemplate);
    if (!label || !template) continue;

    // Ids key the list in the UI: a missing or repeated one gets a fresh id.
    let id = typeof savedId === "string" ? savedId.trim() : "";
    for (let n = 1; !id || ids.has(id); n++) id = `phrase-${n}`;
    ids.add(id);
    phrases.push({ id, label, template });
  }
  return phrases.length ? phrases : defaults();
}
