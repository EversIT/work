'use client';

import { Button } from '@heroui/react';
import { useLocale, useTranslations } from 'next-intl';
import { issueAssignees, issueTitle, issueType } from '../../lib/issue';
import { stageOf } from '../../lib/cards';
import { formatDate } from '../../lib/format';
import { IssueTypeIcon, PointsBadge, PriorityIcon } from '../issue/issue-ui';
import { StatusPicker } from '../issue/status-picker';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { groupCards } from '../../lib/grouping';
import { Grouped } from './grouped';
import type { ViewOptions, ViewProps } from './types';

/** The list view: one dense row per issue with type, key, summary, status, priority and assignee. */
export function ListView({
  list,
  stages,
  fields,
  cards,
  members,
  view,
  onOpen,
  onPeek,
  onMove,
}: ViewProps) {
  const locale = useLocale();
  const t = useTranslations('views');
  const ctx = useWorkspaceCtx();
  const canWrite =
    ctx.members.find((m) => m.user_id === ctx.me?.id)?.role !== 'viewer';
  const groups = groupCards(
    cards,
    ((view.options ?? {}) as ViewOptions).groupBy,
    { listId: list.id, stages, fields, members, noValue: t('noValue') },
  );
  const rows = (items: typeof cards) => (
    <div
      className="overflow-hidden rounded-2xl border border-separator bg-surface shadow-xs"
      data-testid="issue-list"
    >
      <ul className="divide-y divide-separator">
        {items.map((card) => {
          const type = issueType(card, ctx.cardTypes);
          const stage = stages.find((s) => s.id === stageOf(card, list.id));
          const people = issueAssignees(card, ctx.cardTypes, members);
          return (
            <li
              key={card.id}
              className="flex min-h-11 items-center gap-3 px-4 py-1.5 transition-colors hover:bg-default/50"
            >
              <IssueTypeIcon
                icon={type?.icon}
                color={type?.color}
                title={type?.name}
              />
              <span className="w-20 shrink-0 text-xs font-medium text-muted">
                {card.key}
              </span>
              <Button
                onPress={() => onOpen(card.id)}
                onHoverStart={() => onPeek?.(card.id)}
                onFocus={() => onPeek?.(card.id)}
                variant="ghost"
                size="sm"
                className="h-auto min-w-0 justify-start px-1 py-0.5 font-normal flex-1"
              >
                <span className="truncate">
                  {issueTitle(card, ctx.cardTypes)}
                </span>
              </Button>
              {typeof card.data.due_at === 'string' && (
                <span className="hidden text-xs text-muted sm:inline">
                  {formatDate(card.data.due_at, locale)}
                </span>
              )}
              <span className="flex w-4 shrink-0">
                <PriorityIcon value={card.data.priority} />
              </span>
              <span className="flex w-7 shrink-0 justify-center">
                <PointsBadge value={card.data.story_points} />
              </span>
              {stage && (
                <StatusPicker
                  stages={stages}
                  stage={stage}
                  canWrite={canWrite}
                  onChange={(stageId) => onMove(card, stageId)}
                />
              )}
              <span className="w-6">
                {people[0] && <UserAvatar user={people[0]} size="sm" />}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
  return (
    <Grouped groups={groups} all={rows(cards)} render={(g) => rows(g.cards)} />
  );
}
