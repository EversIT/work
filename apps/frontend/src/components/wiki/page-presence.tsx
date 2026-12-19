'use client';

import { Eye, Pencil } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import { useMe } from '../../api/generated/auth/auth';
import type { Viewer } from '../../api/generated/model';
import {
  leaveWikiPage,
  putWikiPageViewing,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { useLogo } from '../../lib/logos';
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

/** One person on the page: their own picture or coloured initials, and a pencil or an eye. */
function Person({
  id,
  name,
  editing,
  you,
}: {
  id: string;
  name: string;
  editing: boolean;
  you?: boolean;
}) {
  const t = useTranslations('wiki.presence');
  const picture = useLogo(undefined, 'user', id);
  const state = editing ? t('editing') : t('viewing');
  const who = you ? t('you', { name }) : name;
  return (
    <li
      className="relative"
      title={`${who} · ${state}`}
      data-testid={`wiki-presence-${editing ? 'editing' : 'viewing'}${you ? '-you' : ''}`}
    >
      <span
        className={`flex size-7 items-center justify-center overflow-hidden rounded-full text-[0.65rem] font-semibold text-white ring-2 ${you ? 'ring-accent' : 'ring-surface'}`}
        style={{ backgroundColor: colorFor(id) }}
      >
        {picture ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img src={picture} alt="" className="size-full object-cover" />
        ) : (
          initials(name)
        )}
      </span>
      <span
        aria-hidden
        className="absolute -right-0.5 -bottom-0.5 flex size-3.5 items-center justify-center rounded-full bg-surface text-muted ring-1 ring-separator"
      >
        {editing ? (
          <Pencil size={8} className="text-accent" />
        ) : (
          <Eye size={8} />
        )}
      </span>
      <span className="sr-only">
        {who}: {state}
      </span>
    </li>
  );
}

/**
 * Who is on the page right now, as in Confluence: round avatars, you first, with a pencil for
 * those editing and an eye for those only reading.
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
  const me = body(useMe().data);
  const rest = others.filter((v) => v.user_id !== me?.id);
  const shown = rest.slice(0, 4);
  const label = [
    me &&
      `${t('you', { name: `${me.first_name} ${me.last_name}`.trim() })} (${editing ? t('editing') : t('viewing')})`,
    ...rest.map(
      (v) => `${v.name} (${v.editing ? t('editing') : t('viewing')})`,
    ),
  ]
    .filter(Boolean)
    .join(', ');
  if (!me && rest.length === 0) return null;
  return (
    <ul
      className="mr-1 flex -space-x-1.5"
      aria-label={t('onThisPage', { count: rest.length })}
      title={label}
      data-testid="wiki-presence"
    >
      {me && (
        <Person
          id={me.id}
          name={`${me.first_name} ${me.last_name}`.trim()}
          editing={editing}
          you
        />
      )}
      {shown.map((v) => (
        <Person
          key={v.user_id}
          id={v.user_id}
          name={v.name}
          editing={v.editing}
        />
      ))}
      {rest.length > shown.length && (
        <li className="flex size-7 items-center justify-center rounded-full bg-default text-[0.65rem] font-semibold ring-2 ring-surface">
          +{rest.length - shown.length}
        </li>
      )}
    </ul>
  );
}
