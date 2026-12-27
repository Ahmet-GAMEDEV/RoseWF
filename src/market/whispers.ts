/** Enough to scroll back through, while a session open for days stays small. */
export const MAX_WHISPERS = 100;

export interface WhisperViewState {
  /** Without a login there is no message list that could hold it. */
  loggedIn: boolean;
  /** The trading page is on screen, in a window that is not hidden. */
  visible: boolean;
  tab: "listings" | "messages";
}

/** Whether a message that arrives now is one the player has yet to see. */
export const isUnread = ({ loggedIn, visible, tab }: WhisperViewState): boolean =>
  loggedIn && !(visible && tab === "messages");

/** Add the newest message at the end, dropping the oldest beyond the limit. */
export function appendWhisper<T>(list: readonly T[], next: T): T[] {
  return [...list.slice(-(MAX_WHISPERS - 1)), next];
}
