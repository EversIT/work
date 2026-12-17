'use client';

import { Popover, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { SmilePlus, Star } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  getGetWikiPageReactionsQueryKey,
  getGetWikiPageStarQueryKey,
  putWikiPageReaction,
  putWikiPageStar,
  useGetWikiPageReactions,
  useGetWikiPageStar,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';

/** The emojis a page can be reacted with (the server offers the same). */
export const REACTIONS = [
  '👍',
  '👏',
  '❤️',
  '🎉',
  '😄',
  '😮',
  '🙏',
  '🚀',
  '👀',
  '✅',
] as const;

const cached = <T,>(data: T) => ({
  status: 200 as const,
  data,
  headers: new Headers(),
});

/**
 * Who reacted to the page: one chip per emoji with its count (filled when it is yours; a click
 * adds or takes back your reaction), and a button to add another.
 */
export function PageReactions({ pageId }: { pageId: string }) {
  const t = useTranslations('wiki.reactions');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const reactions = body(useGetWikiPageReactions(pageId).data) ?? [];
  const react = async (emoji: string, on: boolean) => {
    try {
      const next = body(await putWikiPageReaction(pageId, { emoji, on }));
      if (next)
        qc.setQueryData(getGetWikiPageReactionsQueryKey(pageId), cached(next));
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    }
  };
  return (
    <div
      className="flex flex-wrap items-center gap-1.5"
      data-testid="wiki-reactions"
    >
      {reactions.map((r) => (
        <button
          key={r.emoji}
          type="button"
          aria-pressed={r.mine}
          title={r.names.join(', ')}
          onClick={() => void react(r.emoji, !r.mine)}
          className={`flex h-7 items-center gap-1 rounded-full border px-2 text-sm transition ${
            r.mine
              ? 'border-accent bg-accent-soft text-accent'
              : 'border-separator hover:border-accent/50'
          }`}
          data-testid={`wiki-reaction-${r.emoji}`}
        >
          <span aria-hidden>{r.emoji}</span>
          <span className="text-xs font-medium">{r.count}</span>
          <span className="sr-only">
            {t('summary', { names: r.names.join(', '), count: r.count })}
          </span>
        </button>
      ))}
      <Popover>
        <Popover.Trigger>
          <button
            type="button"
            aria-label={t('add')}
            className="flex h-7 items-center gap-1 rounded-full border border-dashed border-separator px-2 text-xs text-muted transition hover:border-accent/50 hover:text-accent"
            data-testid="wiki-add-reaction"
          >
            <SmilePlus size={14} />
            {reactions.length === 0 && t('add')}
          </button>
        </Popover.Trigger>
        <Popover.Content placement="bottom start">
          <Popover.Dialog>
            <ul
              className="grid grid-cols-5 gap-1 p-2"
              aria-label={t('pick')}
              data-testid="wiki-reaction-picker"
            >
              {REACTIONS.map((emoji) => {
                const mine = reactions.some((r) => r.emoji === emoji && r.mine);
                return (
                  <li key={emoji}>
                    <button
                      type="button"
                      aria-pressed={mine}
                      onClick={() => void react(emoji, !mine)}
                      className={`flex size-9 items-center justify-center rounded-lg text-xl hover:bg-default ${
                        mine ? 'bg-accent-soft' : ''
                      }`}
                    >
                      {emoji}
                    </button>
                  </li>
                );
              })}
            </ul>
          </Popover.Dialog>
        </Popover.Content>
      </Popover>
    </div>
  );
}

/** Stars the page for oneself (and takes the star back): they are listed on the wiki's home. */
export function StarButton({ pageId }: { pageId: string }) {
  const t = useTranslations('wiki.star');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const starred = body(useGetWikiPageStar(pageId).data)?.starred ?? false;
  const toggle = async () => {
    try {
      const next = body(await putWikiPageStar(pageId, { starred: !starred }));
      if (next)
        qc.setQueryData(getGetWikiPageStarQueryKey(pageId), cached(next));
      // The list on the wiki's home follows.
      await qc.invalidateQueries({
        predicate: (q) => JSON.stringify(q.queryKey).includes('/wiki/starred'),
      });
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    }
  };
  return (
    <button
      type="button"
      aria-pressed={starred}
      aria-label={starred ? t('remove') : t('add')}
      title={starred ? t('remove') : t('add')}
      onClick={() => void toggle()}
      className="flex size-8 items-center justify-center rounded-lg text-muted hover:bg-default"
      data-testid="wiki-star"
    >
      <Star
        size={18}
        className={starred ? 'fill-warning text-warning' : undefined}
      />
    </button>
  );
}
