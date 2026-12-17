'use client';

import { Badge, Button, Popover, Spinner, toast } from '@heroui/react';
import { useInfiniteQuery, useQueryClient } from '@tanstack/react-query';
import {
  ArrowRightLeft,
  AtSign,
  Bell,
  Eye,
  Megaphone,
  MessageSquare,
  Siren,
  Sparkles,
  UserMinus,
  UserPlus,
  Zap,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import { getCard } from '../../api/generated/cards/cards';
import {
  listNotifications,
  useMarkAllNotificationsRead,
  useMarkNotificationRead,
} from '../../api/generated/notifications/notifications';
import type { NotificationOut } from '../../api/generated/model';
import { useAiStatus } from '../../lib/ai';
import { body, errorKind, serverMessage } from '../../lib/api';
import { relativeTime } from '../../lib/format';
import { digest } from '../../lib/notification-digest';
import { opsHref } from '../../lib/ops-links';
import { routes } from '../../lib/routes';

const DIGEST_TYPES = {
  mention: 1,
  assigned: 1,
  unassigned: 1,
  comment: 1,
  stage_updated: 1,
  subscription: 1,
  automation: 1,
  system_announcement: 1,
};

/** How many notifications one load brings. */
const PAGE = 50;

/** The kinds of notification with their own icon and title; anything else is just an update. */
const ICONS = {
  mention: AtSign,
  assigned: UserPlus,
  unassigned: UserMinus,
  comment: MessageSquare,
  stage_updated: ArrowRightLeft,
  subscription: Eye,
  automation: Zap,
  system_announcement: Megaphone,
};

const kindOf = (type: string) =>
  type in ICONS ? (type as keyof typeof ICONS) : 'other';

const isOps = (n: NotificationOut) =>
  n.related_resource_type === 'ops_alert' ||
  n.related_resource_type === 'ops_incident';

/**
 * The bell in the top bar: the notifications open right below it, so reading them does not leave
 * the page you are on.
 */
export function NotificationBell({ unread }: { unread: number }) {
  const t = useTranslations('notifications');
  const [open, setOpen] = useState(false);
  return (
    <Popover isOpen={open} onOpenChange={setOpen}>
      <Badge.Anchor>
        <Button
          isIconOnly
          variant="ghost"
          size="sm"
          aria-label={t('title')}
          data-testid="bell"
        >
          <Bell size={18} />
        </Button>
        {unread > 0 && (
          <Badge color="danger" size="sm" data-testid="unread-count">
            {unread > 9 ? '9+' : unread}
          </Badge>
        )}
      </Badge.Anchor>
      <Popover.Content
        placement="bottom end"
        className="w-[26rem] max-w-[calc(100vw-1rem)] overflow-hidden"
      >
        <Popover.Dialog aria-label={t('title')} className="p-0">
          <Inbox onNavigate={() => setOpen(false)} />
        </Popover.Dialog>
      </Popover.Content>
    </Popover>
  );
}

function Inbox({ onNavigate }: { onNavigate: () => void }) {
  const t = useTranslations('notifications');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const router = useRouter();
  const list = useInfiniteQuery({
    // Starts like the generated keys, so marking as read and new events reload it.
    queryKey: ['/api/v1/notifications', 'inbox'],
    queryFn: async ({ pageParam }) =>
      body(await listNotifications({ page: pageParam, limit: PAGE })) ?? [],
    initialPageParam: 1,
    getNextPageParam: (last, pages) =>
      last.length === PAGE ? pages.length + 1 : undefined,
  });
  // A notification that arrives between two loads shifts the pages; show each one once.
  const items = list.data && [
    ...new Map(list.data.pages.flat().map((n) => [n.id, n])).values(),
  ];
  const markAll = useMarkAllNotificationsRead();
  const markOne = useMarkNotificationRead();
  const ai = useAiStatus();
  const [summary, setSummary] = useState(false);
  const groups = digest(items ?? []);
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  const reload = () =>
    qc.invalidateQueries({ queryKey: ['/api/v1/notifications'] });
  const go = (href: string) => {
    onNavigate();
    router.push(href);
  };
  const openCard = async (cardId: string) => {
    // Notifications know the issue by id; the address uses its key.
    const card = body(await getCard(cardId).catch(() => undefined));
    if (card) go(routes.browse(card.key));
  };
  const open = async (n: NotificationOut) => {
    if (!n.is_read) {
      await markOne.mutateAsync({ id: n.id }).catch(() => undefined);
      await reload();
    }
    if (isOps(n)) {
      // Alerts and incidents of operations open on their own pages.
      const href = await opsHref(
        n.related_resource_type,
        n.related_resource_id,
      );
      if (href) go(href);
    } else if (n.related_resource_type === 'card' && n.related_resource_id) {
      await openCard(n.related_resource_id);
    }
  };
  return (
    <div className="flex max-h-[70vh] flex-col">
      <div className="flex items-center gap-2 border-b border-separator px-3 py-2">
        <h2 className="min-w-0 flex-1 text-sm font-semibold">{t('title')}</h2>
        {ai && groups.length > 0 && (
          <Button
            variant="ghost"
            size="sm"
            aria-pressed={summary}
            onPress={() => setSummary((s) => !s)}
            data-testid="digest-toggle"
          >
            <Sparkles size={14} aria-hidden />
            {t('digestTitle')}
          </Button>
        )}
        <Button
          variant="tertiary"
          size="sm"
          isPending={markAll.isPending}
          onPress={async () => {
            try {
              await markAll.mutateAsync();
              await reload();
            } catch (e) {
              fail(e);
            }
          }}
          data-testid="mark-all"
        >
          {t('markAll')}
        </Button>
      </div>
      <div className="overflow-y-auto">
        {summary && groups.length > 0 && (
          <section
            aria-label={t('digestTitle')}
            className="border-b border-separator bg-surface-secondary p-3"
            data-testid="notification-digest"
          >
            <h2 className="flex items-center gap-1.5 text-sm font-semibold">
              <Sparkles size={14} aria-hidden />
              {t('digestTitle')}
            </h2>
            <p className="mb-2 text-xs text-muted">{t('digestHelp')}</p>
            <ul className="flex flex-col divide-y divide-separator">
              {groups.map((g) => {
                const others = Object.entries(g.counts)
                  .map(
                    ([type, count]) =>
                      [type, count - (type === g.lead.type ? 1 : 0)] as const,
                  )
                  .filter(([, count]) => count > 0);
                return (
                  <li
                    key={g.cardId ?? 'other'}
                    className="flex items-start gap-2 py-2 text-sm"
                  >
                    <div className="min-w-0 flex-1">
                      <p className="font-medium">{g.lead.message}</p>
                      {others.length > 0 && (
                        <p className="text-xs text-muted">
                          {t('digestMore', {
                            count: g.notifications.length - 1,
                            types: others
                              .map(([type, count]) =>
                                t(
                                  `digestType.${type in DIGEST_TYPES ? type : 'other'}`,
                                  { count },
                                ),
                              )
                              .join(', '),
                          })}
                        </p>
                      )}
                    </div>
                    {g.cardId && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onPress={() => g.cardId && openCard(g.cardId)}
                      >
                        {t('digestOpen')}
                      </Button>
                    )}
                    <Button
                      size="sm"
                      variant="ghost"
                      data-testid="digest-read"
                      onPress={async () => {
                        await Promise.all(
                          g.notifications.map((n) =>
                            markOne
                              .mutateAsync({ id: n.id })
                              .catch(() => undefined),
                          ),
                        );
                        await reload();
                      }}
                    >
                      {t('digestRead')}
                    </Button>
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        {list.isError && !items ? (
          <p className="p-4 text-sm text-danger">
            {serverMessage(list.error) ?? te(errorKind(list.error))}
          </p>
        ) : !items ? (
          <div className="flex justify-center p-6">
            <Spinner size="sm" />
          </div>
        ) : items.length === 0 ? (
          <p className="p-6 text-center text-sm text-muted">{t('empty')}</p>
        ) : null}
        <ul
          className="divide-y divide-separator"
          data-testid="notification-list"
        >
          {(items ?? []).map((n) => {
            const kind = kindOf(n.type);
            const Icon = isOps(n)
              ? Siren
              : kind === 'other'
                ? Bell
                : ICONS[kind];
            return (
              <li key={n.id}>
                <button
                  type="button"
                  className="flex w-full items-start gap-3 px-3 py-2.5 text-left transition-colors hover:bg-default/60"
                  onClick={() => void open(n)}
                >
                  <span
                    className={`mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-full ${
                      n.is_read
                        ? 'bg-default text-muted'
                        : 'bg-accent-soft text-accent'
                    }`}
                  >
                    <Icon size={16} aria-hidden />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="flex items-baseline gap-2">
                      <span
                        className={`min-w-0 flex-1 truncate text-sm ${n.is_read ? 'text-muted' : 'font-semibold'}`}
                      >
                        {t(`kind.${kind}`)}
                      </span>
                      <span className="shrink-0 text-xs text-muted">
                        {relativeTime(n.created_at, locale)}
                      </span>
                    </span>
                    <span className="block text-sm text-muted">
                      {n.message}
                    </span>
                  </span>
                  {!n.is_read && (
                    <span className="mt-2 size-2 shrink-0 rounded-full bg-accent">
                      <span className="sr-only">{t('unread')}</span>
                    </span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
        {list.hasNextPage && (
          <div className="border-t border-separator p-2">
            <Button
              variant="ghost"
              size="sm"
              fullWidth
              isPending={list.isFetchingNextPage}
              onPress={async () => {
                const next = await list.fetchNextPage();
                if (next.isFetchNextPageError) fail(next.error);
              }}
              data-testid="notifications-older"
            >
              {t('loadOlder')}
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}
