'use client';

import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useQueryClient } from '@tanstack/react-query';
import { useTranslations } from 'next-intl';
import { createContext, useContext, useEffect, useState } from 'react';
import { hasAccessToken, refreshSession } from '../api/fetcher';

type Status = 'loading' | 'authed' | 'anon';
const Ctx = createContext<Status>('loading');

export const useAuthStatus = () => useContext(Ctx);

/**
 * The access token only lives in memory, so after a reload the session is restored from the
 * HttpOnly refresh cookie. Children render only once a valid session exists.
 */
export function AuthGate({ children }: { children: React.ReactNode }) {
  const router = useRouter();
  const path = usePathname();
  const search = useSearchParams().toString();
  const [status, setStatus] = useState<Status>(
    hasAccessToken() ? 'authed' : 'loading',
  );

  const qc = useQueryClient();
  const t = useTranslations('auth');
  // Failed attempts to reach the server; a valid session is not given up on an outage.
  const [failures, setFailures] = useState(0);

  useEffect(() => {
    if (status !== 'loading') return;
    let cancelled = false;
    const wait =
      failures === 0 ? 0 : Math.min(1000 * 2 ** (failures - 1), 15_000);
    const timer = setTimeout(() => {
      refreshSession().then((r) => {
        if (cancelled) return;
        if (r === 'unavailable') setFailures((n) => n + 1);
        else setStatus(r === 'ok' ? 'authed' : 'anon');
      });
    }, wait);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [status, failures]);

  useEffect(() => {
    if (status === 'anon') {
      // Nothing of the previous account may show for whoever signs in next in this tab.
      qc.clear();
      const full = path ? `${path}${search ? `?${search}` : ''}` : '/';
      const next = full !== '/' ? `?next=${encodeURIComponent(full)}` : '';
      router.replace(`/login${next}`);
    }
  }, [status, router, path, search, qc]);

  if (status === 'loading' && failures > 0)
    return (
      <output
        className="block p-8 text-center text-sm text-muted"
        data-testid="reconnecting"
      >
        {t('reconnecting')}
      </output>
    );
  if (status !== 'authed') return null;
  return <Ctx.Provider value={status}>{children}</Ctx.Provider>;
}
