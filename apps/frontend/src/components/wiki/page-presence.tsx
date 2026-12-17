'use client';

import { Eye, Pencil } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import type { Viewer } from '../../api/generated/model';
import {
  leaveWikiPage,
  putWikiPageViewing,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { colorFor, initials } from '../../lib/presence';

/** How often an open page reports itself (the server counts someone present for 40 seconds). */
const BEAT_MS = 15_000;

/**
 * Tells the server that this page is open (and whether it is being edited) and returns the others
 * who have it open too.
 */
export function usePagePresence(pageId: string, editing: boolean): Viewer[] {
  const [others, setOthers] = useState<Viewer[]>([]);
  useEffect(() => {
    let stopped = false;
    const beat = async () => {
      try {
        const list = body(await putWikiPageViewing(pageId, { editing }));
        if (!stopped && list) setOthers(list);
      } catch {
        // Presence is a nicety: a failed report is simply tried again at the next beat.
      }
    };
    void beat();
    const timer = setInterval(() => {
      if (document.visibilityState === 'visible') void beat();
    }, BEAT_MS);
    return () => {
      stopped = true;
      clearInterval(timer);
      void leaveWikiPage(pageId).catch(() => {});
    };
  }, [pageId, editing]);
  return others;
}

/**
 * Who is on the page right now, as in Confluence: round avatars, with a pencil for those editing
 * and an eye for those only reading.
 */
export function PagePresence({
  pageId,
  editing,
}: {
  pageId: string;
  editing: boolean;
}) {
  const t = useTranslations('wiki.presence');
  const others = usePagePresence(pageId, editing);
  if (others.length === 0) return null;
  const shown = others.slice(0, 5);
  const label = others
    .map((v) => `${v.name} (${v.editing ? t('editing') : t('viewing')})`)
    .join(', ');
  return (
    <ul
      className="mr-1 flex -space-x-1.5"
      aria-label={t('onThisPage', { count: others.length })}
      title={label}
      data-testid="wiki-presence"
    >
      {shown.map((v) => (
        <li
          key={v.user_id}
          className="relative"
          title={`${v.name} · ${v.editing ? t('editing') : t('viewing')}`}
          data-testid={`wiki-presence-${v.editing ? 'editing' : 'viewing'}`}
        >
          <span
            className="flex size-7 items-center justify-center rounded-full text-[0.65rem] font-semibold text-white ring-2 ring-surface"
            style={{ backgroundColor: colorFor(v.user_id) }}
          >
            {initials(v.name)}
          </span>
          <span
            aria-hidden
            className="absolute -right-0.5 -bottom-0.5 flex size-3.5 items-center justify-center rounded-full bg-surface text-muted ring-1 ring-separator"
          >
            {v.editing ? (
              <Pencil size={8} className="text-accent" />
            ) : (
              <Eye size={8} />
            )}
          </span>
          <span className="sr-only">
            {v.name}: {v.editing ? t('editing') : t('viewing')}
          </span>
        </li>
      ))}
      {others.length > shown.length && (
        <li className="flex size-7 items-center justify-center rounded-full bg-default text-[0.65rem] font-semibold ring-2 ring-surface">
          +{others.length - shown.length}
        </li>
      )}
    </ul>
  );
}
