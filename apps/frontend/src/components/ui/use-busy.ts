import { useState } from 'react';

/**
 * For a switch or checkbox that saves as soon as it is touched: turn it off while `run` is busy,
 * so a second click cannot overwrite the first one with stale values.
 */
export function useBusy() {
  const [busy, setBusy] = useState(false);
  const run = async (work: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await work();
    } finally {
      setBusy(false);
    }
  };
  return [busy, run] as const;
}
