'use client';

import { useEffect, useState } from 'react';

/** The current time in milliseconds, renewed every `every` milliseconds (a minute by default). */
export function useNow(every = 60_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), every);
    return () => clearInterval(id);
  }, [every]);
  return now;
}
