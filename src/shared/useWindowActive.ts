import { useEffect, useState } from "react";

const isActive = () => !document.hidden && document.hasFocus();

/** Whether the window is on screen and focused, i.e. the player is looking at it. */
export function useWindowActive() {
  const [active, setActive] = useState(isActive);
  useEffect(() => {
    const update = () => setActive(isActive());
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    document.addEventListener("visibilitychange", update);
    update();
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);
  return active;
}
