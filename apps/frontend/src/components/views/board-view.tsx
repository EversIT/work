'use client';

import { Button } from '@heroui/react';
import { ListChecks, Plus } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { issueAssignees, issueTitle, issueType } from '../../lib/issue';
import { stageOf } from '../../lib/cards';
import {
  IssueTypeIcon,
  PointsBadge,
  PriorityIcon,
  statusColor,
  statusVars,
} from '../jira/issue-ui';
import { useCreateIssue } from '../shell/create-issue-context';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import type { ViewProps } from './types';

/** Jira board: one column per status, issue cards with type, key, priority, points and assignee. */
export function BoardView({
  list,
  stages,
  cards,
  members,
  onOpen,
  onPeek,
  onMove,
  activeSprintId,
}: ViewProps) {
  const t = useTranslations('views');
  const ctx = useWorkspaceCtx();
  const create = useCreateIssue();
  const [over, setOver] = useState<string | null>(null);
  // While an issue is dragged: the status it comes from, so that columns the workflow does not
  // allow fade out and do not take it.
  const [from, setFrom] = useState<string | null>(null);
  const source = stages.find((s) => s.id === from);
  const allowed = (to: string) =>
    !source ||
    to === source.id ||
    !source.next?.length ||
    source.next.includes(to);

  return (
    <div
      className="flex items-start gap-3 overflow-x-auto px-1 pb-4 pt-1"
      data-testid="board"
    >
      {stages.map((stage) => {
        const inStage = cards.filter((c) => stageOf(c, list.id) === stage.id);
        const open = allowed(stage.id);
        return (
          <div
            key={stage.id}
            aria-label={stage.name}
            data-testid={`stage-${stage.name}`}
            data-blocked={open ? undefined : 'true'}
            className={`flex w-[272px] shrink-0 flex-col rounded-2xl bg-surface-secondary p-2 transition-opacity ${over === stage.id ? 'ring-2 ring-accent' : ''} ${open ? '' : 'opacity-40'}`}
            onDragOver={(e) => {
              if (!open) return;
              e.preventDefault();
              setOver(stage.id);
            }}
            onDragLeave={() => setOver((o) => (o === stage.id ? null : o))}
            onDrop={(e) => {
              e.preventDefault();
              setOver(null);
              setFrom(null);
              if (!open) return;
              const card = cards.find(
                (c) => c.id === e.dataTransfer.getData('text/card-id'),
              );
              if (card && stageOf(card, list.id) !== stage.id)
                onMove(card, stage.id);
            }}
          >
            <header className="px-1.5 pb-2 pt-1 text-xs font-semibold uppercase tracking-wide text-muted">
              <span
                className="mr-1.5 inline-block size-2.5 rounded-full border border-(--pill-fg) bg-(--pill-bg) align-[-1px]"
                style={statusVars(
                  statusColor(stage, stages[0]?.id === stage.id),
                )}
                aria-hidden
              />
              {stage.name}{' '}
              <span className="ml-1 font-normal">{inStage.length}</span>
              {stage.is_completed && (
                <span className="ml-1 text-success">✓</span>
              )}
            </header>
            <div className="flex flex-col gap-1.5">
              {inStage.map((card) => {
                const type = issueType(card, ctx.cardTypes);
                const people = issueAssignees(card, ctx.cardTypes, members);
                return (
                  <button
                    type="button"
                    key={card.id}
                    draggable
                    data-testid={`card-${issueTitle(card, ctx.cardTypes)}`}
                    onDragStart={(e) => {
                      e.dataTransfer.setData('text/card-id', card.id);
                      setFrom(stage.id);
                    }}
                    onDragEnd={() => setFrom(null)}
                    onClick={() => onOpen(card.id)}
                    onMouseEnter={() => onPeek?.(card.id)}
                    onFocus={() => onPeek?.(card.id)}
                    className="block w-full cursor-pointer rounded-xl border border-separator bg-surface p-3 text-left shadow-sm transition-shadow hover:shadow-md focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                  >
                    <p className="text-sm text-foreground">
                      {issueTitle(card, ctx.cardTypes)}
                    </p>
                    <div className="mt-3 flex items-center gap-2">
                      <IssueTypeIcon
                        icon={type?.icon}
                        color={type?.color}
                        title={type?.name}
                      />
                      <span className="text-xs font-medium text-muted">
                        {card.key}
                      </span>
                      <span className="ml-auto flex items-center gap-1.5">
                        {card.checklist_total > 0 && (
                          <span
                            className={`flex items-center gap-0.5 rounded px-1 text-[11px] tabular-nums ${card.checklist_done === card.checklist_total ? 'bg-success-soft text-success' : 'text-muted'}`}
                            title={t('checklistProgress', {
                              done: card.checklist_done,
                              total: card.checklist_total,
                            })}
                            data-testid="card-checklist"
                          >
                            <ListChecks size={12} />
                            {card.checklist_done}/{card.checklist_total}
                          </span>
                        )}
                        <PriorityIcon value={card.data.priority} />
                        <PointsBadge value={card.data.story_points} />
                        {people[0] && <UserAvatar user={people[0]} size="sm" />}
                      </span>
                    </div>
                  </button>
                );
              })}
            </div>
            <Button
              onPress={() =>
                create.open({
                  listId: list.id,
                  stageId: stage.id,
                  sprintId:
                    list.methodology === 'scrum' ? activeSprintId : undefined,
                })
              }
              data-testid={`add-card-${stage.name}`}
              variant="ghost"
              size="sm"
              className="mt-1.5 justify-start text-muted"
            >
              <Plus size={14} />
              {t('createIssue')}
            </Button>
          </div>
        );
      })}
    </div>
  );
}
