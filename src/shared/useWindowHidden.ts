import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { TAURI_EVENTS } from "../constants/tauri";

/** Whether the window is in the tray or otherwise out of sight. */
export function useWindowHidden() {
  const [hidden, setHidden] = useState(() => document.hidden);
  useEffect(() => {
    const update = () => setHidden(document.hidden);
    // Not every webview reports going to the tray and back as a visibility
    // change: the app announces the first, and focus gives away the second.
    const unlisten = listen(TAURI_EVENTS.WINDOW_HIDDEN, () => setHidden(true));
    document.addEventListener("visibilitychange", update);
    window.addEventListener("focus", update);
    return () => {
      unlisten.then(off => off());
      document.removeEventListener("visibilitychange", update);
      window.removeEventListener("focus", update);
    };
  }, []);
  return hidden;
}
