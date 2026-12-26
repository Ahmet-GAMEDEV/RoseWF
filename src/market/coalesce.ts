/**
 * Never runs `task` twice at once. Calls made while it runs collapse into one
 * more run afterwards: that run started too early to have seen what they are
 * asking about, so dropping them would leave a stale list on screen.
 */
export function coalesce(task: () => Promise<void>): () => Promise<void> {
  let running: Promise<void> | null = null;
  let again = false;
  const drain = async () => {
    try {
      while (again) {
        again = false;
        await task();
      }
    } finally {
      running = null;
    }
  };
  return () => {
    again = true;
    return (running ??= drain());
  };
}
