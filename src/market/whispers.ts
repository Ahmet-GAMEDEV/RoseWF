/** Enough to scroll back through, while a session open for days stays small. */
export const MAX_WHISPERS = 100;

/** Add the newest message at the end, dropping the oldest beyond the limit. */
export function appendWhisper<T>(list: readonly T[], next: T): T[] {
  return [...list.slice(-(MAX_WHISPERS - 1)), next];
}
