'use client';

import {
  Button,
  Dropdown,
  Spinner,
  buttonVariants,
  toast,
} from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  cardPlaceholder,
  invalidateCards,
  invalidatePath,
} from '../../lib/query';
import {
  Archive,
  Zap,
  ChevronRight,
  Eye,
  EyeOff,
  Link2,
  MoreHorizontal,
  Plus,
  Trash2,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useEffect, useRef, useState } from 'react';
import { rememberIssue } from '../../lib/recent-issues';
import {
  useCreateCard,
  useArchiveCard,
  useDeleteCard,
  useGetCard,
  useGetCardChildren,
  usePutCardList,
  useUpdateCard,
  putCardSprint,
} from '../../api/generated/cards/cards';
import type { FieldSuggestion } from '../../api/generated/model';
import { useGetList } from '../../api/generated/lists/lists';
import {
  runAutomationManually,
  useListManualRules,
} from '../../api/generated/automations/automations';
import { useListSprints } from '../../api/generated/sprints/sprints';
import {
  getGetCardReleasesQueryKey,
  getListReleasesQueryKey,
  putCardReleases,
  useGetCardReleases,
  useListReleases,
} from '../../api/generated/releases/releases';
import {
  getGetCardComponentsQueryKey,
  getListComponentsQueryKey,
  putCardComponents,
  useGetCardComponents,
  useListComponents,
} from '../../api/generated/components/components';
import {
  useAddWatcher,
  useIsWatching,
  useRemoveWatcher,
} from '../../api/generated/notifications/notifications';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { asStrings } from '../../lib/cards';
import { issueTitle, issueType } from '../../lib/issue';
import { BASE_PATH, routes } from '../../lib/routes';
import { IssueTypeIcon } from '../issue/issue-ui';
import { StatusPicker } from '../issue/status-picker';
import { useCreateIssue } from '../shell/create-issue-context';
import { useWorkspaceCtx, useCanEdit } from '../shell/workspace-context';
import { usePeople } from '../rich/use-people';
import { PanelDialog, PanelCloseButton } from '../ui/panel-dialog';
import { Panel } from '../ui/settings';
import { InlinePicker } from '../ui/inline-picker';
import { AiAssistant } from './ai-assistant';
import { InlineSuggestion, SuggestFieldsButton } from './ai-details';
import { CrmHeader } from './crm-header';
import { CollabField } from '../rich/lazy';
import { FieldEditor } from './field-editor';
import { IssueAppActions, IssueAppPanels } from '../apps/issue-app-panels';
import { IssueActivity } from './issue-activity';
import { IssueChecklists } from '../checklists/issue-checklists';
import { hasFiles, IssueAttachments, useIssueUpload } from './issue-files';
import {
  ServiceRequestPanel,
  useServiceRequest,
} from './service-request-panel';
import { Approvals } from './approvals';
import { InlineTitle } from './inline-title';
import { LinkedIssues } from './linked-issues';
import { TimeTracking } from './time-tracking';
import { confirmAction } from '../ui/confirm-bar';

/** Details-panel order. */
const DETAIL_ORDER = [
  'assignee',
  'reporter',
  'priority',
  'labels',
  'story_points',
  'due_at',
  'starts_at',
  'estimate_hours',
];
const rank = (slug: string) =>
  DETAIL_ORDER.indexOf(slug) === -1 ? 99 : DETAIL_ORDER.indexOf(slug);

export function IssueView({
  cardId,
  variant,
  onClose,
}: {
  cardId: string;
  workspaceId: string;
  variant: 'modal' | 'page';
  onClose: () => void;
}) {
  const t = useTranslations('issue');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const people = usePeople();
  const createIssue = useCreateIssue();
  // An issue opened from a list is already in that list's cache: show it at once while the full
  // record loads, instead of a spinner.
  const card = body(
    useGetCard(cardId, {
      query: { placeholderData: () => cardPlaceholder(qc, cardId) },
    }).data,
  );
  const type = card ? issueType(card, ctx.cardTypes) : undefined;
  const fields = type?.fields ?? [];
  const title = fields.find((f) => f.is_title);
  const key = card?.key;
  const typeId = card?.card_type_id;
  const titleValue =
    card && title && typeof card.data[title.slug] === 'string'
      ? (card.data[title.slug] as string)
      : '';
  // The search offers the issues opened last.
  useEffect(() => {
    if (key && typeId && titleValue)
      rememberIssue(ctx.workspaceId, { key, title: titleValue, typeId });
  }, [ctx.workspaceId, key, typeId, titleValue]);
  const description = fields.find((f) => f.is_description);
  const details = fields
    .filter(
      (f) =>
        !f.is_title && !f.is_description && !['stage', 'card'].includes(f.type),
    )
    .sort((a, b) => rank(a.slug) - rank(b.slug));
  const update = useUpdateCard();
  const canWrite = useCanEdit();
  const del = useDeleteCard();
  const archive = useArchiveCard();
  const manualRules = body(
    useListManualRules(card?.id ?? '', { query: { enabled: !!card?.id } }).data,
  );
  // Values suggested for empty fields, shown under the field until accepted.
  const [suggested, setSuggested] = useState<FieldSuggestion[]>([]);
  const putList = usePutCardList();
  const uploadToIssue = useIssueUpload(cardId, ctx.workspace?.project_id);
  const dropOnIssue = async (files: File[]) => {
    for (const file of files) {
      const pending = toast(t('uploading', { name: file.name }), {
        timeout: 0,
      });
      try {
        if (!(await uploadToIssue(file))) throw new Error('upload failed');
      } catch {
        toast.danger(t('uploadFailed', { name: file.name }));
      } finally {
        toast.close(pending);
      }
    }
  };
  const children = body(useGetCardChildren(cardId).data) ?? [];
  const primary = card?.lists[0];
  const list = body(
    useGetList(primary?.list_id ?? '', { query: { enabled: !!primary } }).data,
  );
  const serviceRequest = useServiceRequest(
    cardId,
    list?.type === 'service_desk',
  );
  const releases =
    body(
      useListReleases(card?.workspace_id ?? '', {
        query: { enabled: !!card },
      }).data,
    ) ?? [];
  const cardReleases = body(useGetCardReleases(cardId).data)?.release_ids ?? [];
  const components =
    body(
      useListComponents(card?.workspace_id ?? '', {
        query: { enabled: !!card },
      }).data,
    ) ?? [];
  const cardComponents =
    body(useGetCardComponents(cardId).data)?.component_ids ?? [];
  const sprints =
    body(
      useListSprints(primary?.list_id ?? '', {
        query: { enabled: !!primary && list?.methodology === 'scrum' },
      }).data,
    ) ?? [];
  const watching =
    body(useIsWatching({ resource_type: 'card', resource_id: cardId }).data)
      ?.watching ?? false;
  const addWatcher = useAddWatcher();
  const removeWatcher = useRemoveWatcher();
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  // A new status for this issue or one of its sub-tasks (the picker offers only allowed ones).
  const moveTo = async (id: string, listId: string, stageId: string) => {
    try {
      await putList.mutateAsync({ id, listId, data: { stage_id: stageId } });
      await invalidateCards(qc);
    } catch (e) {
      fail(e);
    }
  };

  const content = (() => {
    if (!card || !type) {
      return (
        <div className="flex justify-center p-12">
          <Spinner aria-label={t('loading')} />
        </div>
      );
    }
    const patch = async (slug: string, value: unknown) => {
      try {
        await update.mutateAsync({
          id: card.id,
          data: { data: { [slug]: value } },
        });
        await invalidateCards(qc);
      } catch (e) {
        fail(e);
      }
    };
    const stage = list?.stages.find((s) => s.id === primary?.list_stage_id);
    const done = children.filter((c) => {
      const cl = c.lists[0];
      return list?.stages.find((s) => s.id === cl?.list_stage_id)?.is_completed;
    }).length;
    const firstStage = list?.stages[0]?.id;
    const inProgress = children.filter((c) => {
      const st = list?.stages.find((x) => x.id === c.lists[0]?.list_stage_id);
      return !!st && !st.is_completed && st.id !== firstStage;
    }).length;
    const titleText =
      title && typeof card.data[title.slug] === 'string'
        ? (card.data[title.slug] as string)
        : '';
    const assigneeField = details.find((f) => f.is_assignee);
    const mine = ctx.me?.id;
    const assignedToMe =
      !!assigneeField &&
      !!mine &&
      asStrings(card.data[assigneeField.slug]).includes(mine);

    return (
      <div
        className="grid gap-8 lg:grid-cols-[minmax(0,1fr)_22rem]"
        data-testid="card-detail"
      >
        {/* Files dropped anywhere on the issue (outside a text) become attachments. */}
        <div
          className="flex min-w-0 flex-col gap-6"
          onDragOver={(e) => {
            if (canWrite && hasFiles(e)) e.preventDefault();
          }}
          onDrop={(e) => {
            if (!canWrite || !hasFiles(e) || e.defaultPrevented) return;
            e.preventDefault();
            void dropOnIssue(Array.from(e.dataTransfer.files));
          }}
        >
          {type.layout !== 'default' && (
            <CrmHeader
              card={card}
              type={type}
              title={issueTitle(card, ctx.cardTypes)}
            />
          )}
          {title && (
            <div data-testid="issue-title" className="-mx-2">
              <InlineTitle
                label={t('summary')}
                value={
                  typeof card.data[title.slug] === 'string'
                    ? (card.data[title.slug] as string)
                    : ''
                }
                disabled={!canWrite}
                onCommit={(v) => patch(title.slug, v)}
              />
            </div>
          )}
          {type.icon !== 'subtask' && canWrite && (
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="secondary"
                onPress={() =>
                  createIssue.open({
                    listId: primary?.list_id,
                    parentId: card.id,
                    sprintId: primary?.sprint_id,
                  })
                }
                data-testid="add-child"
              >
                <Plus size={14} />
                {t('addChild')}
              </Button>
            </div>
          )}
          {description && (
            <section data-testid="issue-description">
              {description.type === 'rich' ? (
                <CollabField
                  uploadImage={uploadToIssue}
                  label={t('description')}
                  people={people}
                  cardId={card.id}
                  slug={description.slug}
                  value={card.data[description.slug]}
                  canWrite={canWrite}
                  onSave={async (doc) => {
                    // `collab_keep`: this save belongs to the live editing session, so it stays open.
                    await update.mutateAsync({
                      id: card.id,
                      data: {
                        data: { [description.slug]: doc },
                        collab_keep: [description.slug],
                      },
                    });
                    await qc.invalidateQueries({ queryKey: ['cards'] });
                  }}
                />
              ) : (
                <FieldEditor
                  field={description}
                  label={t('description')}
                  value={card.data[description.slug]}
                  members={ctx.members}
                  onCommit={(v) => patch(description.slug, v)}
                />
              )}
            </section>
          )}
          {description?.type === 'rich' && canWrite && (
            <div className="-mt-3 flex flex-wrap gap-2">
              <AiAssistant
                shortcut={card.data[description.slug] ? 'improve' : 'draft'}
                card={card}
                canWrite={canWrite}
                descriptionSlug={description.slug}
                titleSlug={title?.slug}
                title={titleText}
                kind={type.name}
              />
            </div>
          )}
          <IssueChecklists cardId={card.id} canWrite={canWrite} />
          <IssueAttachments
            cardId={card.id}
            projectId={ctx.workspace?.project_id}
            description={description ? card.data[description.slug] : null}
            canWrite={canWrite}
          />
          {type.icon !== 'subtask' && (
            <section aria-label={t('childIssues')} data-testid="subtasks">
              <div className="mb-2 flex items-center justify-between">
                <h3 className="text-base font-semibold">{t('childIssues')}</h3>
                {children.length > 0 && (
                  <span
                    className="text-xs text-muted"
                    data-testid="child-summary"
                  >
                    {t('childProgress', { done, total: children.length })}
                    {' · '}
                    {t('childSummary', {
                      progress: inProgress,
                      todo: children.length - done - inProgress,
                    })}
                  </span>
                )}
              </div>
              {children.length > 0 && (
                <>
                  <div
                    className="mb-3 h-1.5 overflow-hidden rounded-full bg-default"
                    aria-hidden
                  >
                    <div
                      className="h-full rounded-full bg-success transition-all duration-500"
                      style={{ width: `${(done / children.length) * 100}%` }}
                    />
                  </div>
                  <ul className="divide-y divide-separator overflow-hidden rounded-xl border border-separator">
                    {children.map((c) => {
                      const ct = issueType(c, ctx.cardTypes);
                      const st = list?.stages.find(
                        (s) => s.id === c.lists[0]?.list_stage_id,
                      );
                      return (
                        <li
                          key={c.id}
                          className="flex items-center gap-3 px-3 py-2 text-sm transition-colors hover:bg-surface-secondary"
                        >
                          <IssueTypeIcon icon={ct?.icon} color={ct?.color} />
                          <span className="w-20 shrink-0 text-xs text-muted">
                            {c.key}
                          </span>
                          <Link
                            className="min-w-0 flex-1 truncate hover:underline"
                            href={routes.browse(c.key)}
                          >
                            {issueTitle(c, ctx.cardTypes)}
                          </Link>
                          {st && list && (
                            <StatusPicker
                              stages={list.stages}
                              stage={st}
                              canWrite={
                                canWrite && c.lists[0]?.list_id === list.id
                              }
                              onChange={(stageId) =>
                                moveTo(c.id, list.id, stageId)
                              }
                            />
                          )}
                        </li>
                      );
                    })}
                  </ul>
                </>
              )}
              {canWrite && primary && (
                <div className="mt-2 flex flex-wrap items-start gap-2">
                  <AiAssistant
                    shortcut="subtasks"
                    card={card}
                    canWrite={canWrite}
                    titleSlug={title?.slug}
                  />
                </div>
              )}
              {canWrite && primary && (
                <SubtaskAdder
                  listId={primary.list_id}
                  parentId={card.id}
                  sprintId={primary.sprint_id}
                />
              )}
            </section>
          )}
          <LinkedIssues
            cardId={card.id}
            canWrite={canWrite}
            stages={list?.stages}
            listId={primary?.list_id}
          />
          <IssueActivity
            key={card.id}
            cardId={card.id}
            projectId={ctx.workspace?.project_id}
            serviceRequest={!!serviceRequest}
          />
        </div>

        <aside className="flex flex-col gap-4 lg:sticky lg:top-4 lg:max-h-[calc(100vh-2rem)] lg:self-start lg:overflow-y-auto lg:pr-1">
          {list && stage && (
            <StatusPicker
              size="md"
              testId="status-button"
              className="self-start"
              stages={list.stages}
              stage={stage}
              canWrite={canWrite}
              onChange={(stageId) => moveTo(card.id, list.id, stageId)}
            />
          )}

          {serviceRequest && (
            <ServiceRequestPanel request={serviceRequest} issueKey={card.key} />
          )}
          {serviceRequest && (
            <Approvals
              cardId={card.id}
              canWrite={canWrite}
              meId={ctx.me?.id}
              members={ctx.members}
            />
          )}

          <Panel testId="issue-details">
            <Panel.Header className="py-3">
              <Panel.Title>{t('details')}</Panel.Title>
              {canWrite && (
                <SuggestFieldsButton cardId={card.id} onResult={setSuggested} />
              )}
            </Panel.Header>
            <div className="inline-fields flex flex-col py-1.5">
              {details.map((f) => (
                <DetailRow key={f.id} label={f.name}>
                  <FieldEditor
                    field={f}
                    value={card.data[f.slug]}
                    members={ctx.members}
                    hideLabel
                    inline
                    onCommit={(v) => patch(f.slug, v)}
                  />
                  {canWrite &&
                    !card.data[f.slug] &&
                    suggested
                      .filter((x) => x.slug === f.slug)
                      .map((x) => (
                        <InlineSuggestion
                          key={x.slug}
                          suggestion={x}
                          onAccept={() => {
                            setSuggested((all) =>
                              all.filter((y) => y.slug !== x.slug),
                            );
                            void patch(f.slug, x.value);
                          }}
                        />
                      ))}
                  {f.is_assignee && canWrite && mine && !assignedToMe && (
                    <button
                      type="button"
                      onClick={() => patch(f.slug, f.multiple ? [mine] : mine)}
                      className="mt-0.5 px-3 text-xs text-accent hover:underline"
                      data-testid="assign-to-me"
                    >
                      {t('assignToMe')}
                    </button>
                  )}
                </DetailRow>
              ))}
              <DetailRow label={t('components')}>
                <InlinePicker
                  label={t('components')}
                  multiple
                  value={cardComponents}
                  onChange={async (v) => {
                    try {
                      await putCardComponents(card.id, { component_ids: v });
                      await Promise.all([
                        qc.invalidateQueries({
                          queryKey: getGetCardComponentsQueryKey(card.id),
                        }),
                        qc.invalidateQueries({
                          queryKey: getListComponentsQueryKey(
                            card.workspace_id,
                          ),
                        }),
                      ]);
                    } catch (e) {
                      fail(e);
                    }
                  }}
                  options={components.map((c) => ({
                    value: c.id,
                    label: c.name,
                  }))}
                  testId="component-select"
                />
              </DetailRow>
              <DetailRow label={t('releases')}>
                <InlinePicker
                  label={t('releases')}
                  multiple
                  value={cardReleases}
                  onChange={async (v) => {
                    try {
                      await putCardReleases(card.id, { release_ids: v });
                      await Promise.all([
                        qc.invalidateQueries({
                          queryKey: getGetCardReleasesQueryKey(card.id),
                        }),
                        qc.invalidateQueries({
                          queryKey: getListReleasesQueryKey(card.workspace_id),
                        }),
                      ]);
                    } catch (e) {
                      fail(e);
                    }
                  }}
                  options={releases
                    .filter(
                      (r) => !r.released_at || cardReleases.includes(r.id),
                    )
                    .map((r) => ({ value: r.id, label: r.name }))}
                  testId="release-select"
                />
              </DetailRow>
              {primary && list?.methodology === 'scrum' && (
                <DetailRow label={t('sprint')}>
                  <InlinePicker
                    label={t('sprint')}
                    value={[primary.sprint_id ?? '__backlog']}
                    onChange={async (v) => {
                      try {
                        await putCardSprint(card.id, {
                          list_id: primary.list_id,
                          sprint_id:
                            !v[0] || v[0] === '__backlog' ? null : v[0],
                        });
                        await invalidateCards(qc);
                      } catch (e) {
                        fail(e);
                      }
                    }}
                    options={[
                      { value: '__backlog', label: t('backlog') },
                      ...sprints
                        .filter(
                          (s) =>
                            s.state !== 'completed' ||
                            s.id === primary.sprint_id,
                        )
                        .map((s) => ({ value: s.id, label: s.name })),
                    ]}
                    testId="sprint-select"
                  />
                </DetailRow>
              )}
            </div>
          </Panel>

          <TimeTracking
            cardId={card.id}
            canWrite={canWrite}
            meId={ctx.me?.id}
          />
          <p className="px-1 text-xs text-muted">
            {t('createdAt', {
              date: formatDate(card.created_at, locale, true),
            })}
            <br />
            {t('updatedAt', {
              date: formatDate(card.updated_at, locale, true),
            })}
          </p>
          <IssueAppActions card={card} />
          <IssueAppPanels card={card} />
        </aside>
      </div>
    );
  })();

  const actions = card && (
    <div className="flex items-center gap-1">
      <AiAssistant
        card={card}
        canWrite={canWrite}
        titleSlug={title?.slug}
        descriptionSlug={
          description?.type === 'rich' ? description.slug : undefined
        }
      />
      <Button
        size="sm"
        variant="tertiary"
        aria-pressed={watching}
        data-testid="watch"
        onPress={async () => {
          try {
            if (watching)
              await removeWatcher.mutateAsync({
                params: { resource_type: 'card', resource_id: card.id },
              });
            else
              await addWatcher.mutateAsync({
                data: { resource_type: 'card', resource_id: card.id },
              });
            await invalidatePath(qc, '/api/v1/watchers');
          } catch (e) {
            fail(e);
          }
        }}
      >
        {watching ? <EyeOff size={14} /> : <Eye size={14} />}
        {watching ? t('unwatch') : t('watch')}
      </Button>
      <Button
        isIconOnly
        size="sm"
        variant="ghost"
        aria-label={t('copyLink')}
        onPress={() =>
          navigator.clipboard
            ?.writeText(
              `${window.location.origin}${BASE_PATH}${routes.browse(card.key)}`,
            )
            .then(() => toast.success(t('linkCopied')))
        }
      >
        <Link2 size={16} />
      </Button>
      <Dropdown>
        <Dropdown.Trigger
          className={buttonVariants({
            variant: 'ghost',
            isIconOnly: true,
            size: 'sm',
          })}
          aria-label={t('more')}
          data-testid="issue-menu"
        >
          <MoreHorizontal size={16} />
        </Dropdown.Trigger>
        <Dropdown.Popover>
          <Dropdown.Menu
            aria-label={t('more')}
            onAction={async (key) => {
              if (String(key).startsWith('rule:')) {
                try {
                  await runAutomationManually(String(key).slice(5), {
                    card_id: card.id,
                  });
                  toast.success(t('ruleStarted'));
                } catch (e) {
                  fail(e);
                }
                return;
              }
              if (key === 'archive') {
                try {
                  await archive.mutateAsync({ id: card.id });
                  await invalidateCards(qc);
                  toast.success(t('archived'));
                  onClose();
                } catch (e) {
                  fail(e);
                }
                return;
              }
              if (key !== 'delete') return;
              if (!(await confirmAction(t('confirmDelete')))) return;
              try {
                await del.mutateAsync({ id: card.id });
                await invalidateCards(qc);
                onClose();
              } catch (e) {
                fail(e);
              }
            }}
          >
            {(manualRules ?? []).map((r) => (
              <Dropdown.Item key={r.id} id={`rule:${r.id}`} textValue={r.name}>
                <span
                  className="flex items-center gap-2"
                  data-testid={`run-rule-${r.id}`}
                >
                  <Zap size={14} />
                  {t('runRule', { name: r.name })}
                </span>
              </Dropdown.Item>
            ))}
            <Dropdown.Item id="archive" textValue={t('archive')}>
              <span
                className="flex items-center gap-2"
                data-testid="archive-card"
              >
                <Archive size={14} />
                {t('archive')}
              </span>
            </Dropdown.Item>
            <Dropdown.Item id="delete" textValue={t('delete')} variant="danger">
              <span
                className="flex items-center gap-2"
                data-testid="delete-card"
              >
                <Trash2 size={14} />
                {t('delete')}
              </span>
            </Dropdown.Item>
          </Dropdown.Menu>
        </Dropdown.Popover>
      </Dropdown>
    </div>
  );

  const wsKey = ctx.workspace?.key_prefix;
  const listBrief = ctx.lists.find((l) => l.id === primary?.list_id);
  const crumb = card && type && (
    <nav
      aria-label={t('breadcrumb')}
      className="flex min-w-0 flex-wrap items-center gap-1.5 text-sm text-muted"
    >
      {variant === 'page' && wsKey && (
        <>
          <Link href={routes.workspace(wsKey)} className="hover:underline">
            {ctx.workspace?.name}
          </Link>
          <ChevronRight size={12} aria-hidden />
          {listBrief && (
            <>
              <Link
                href={routes.project(wsKey, listBrief.slug)}
                className="hover:underline"
              >
                {listBrief.name}
              </Link>
              <ChevronRight size={12} aria-hidden />
            </>
          )}
        </>
      )}
      <IssueTypeIcon icon={type.icon} color={type.color} title={type.name} />
      <Link
        href={routes.browse(card.key)}
        className="font-medium hover:underline"
        data-testid="issue-key"
      >
        {card.key}
      </Link>
    </nav>
  );

  if (variant === 'page') {
    return (
      <div className="mx-auto max-w-6xl p-6">
        <div className="mb-5 flex items-center justify-between gap-4">
          {crumb}
          {actions}
        </div>
        {content}
      </div>
    );
  }
  return (
    <PanelDialog
      isOpen
      onClose={onClose}
      title={card ? `${card.key}` : t('loading')}
      size="xl"
      testId="issue-dialog"
      focusField={false}
      header={
        <div className="flex items-center justify-between border-separator border-b px-5 py-2.5">
          {crumb ?? <span />}
          <div className="flex items-center gap-1">
            {actions}
            <PanelCloseButton onClose={onClose} className="ml-1" />
          </div>
        </div>
      }
    >
      {content}
    </PanelDialog>
  );
}

/** Label on the left, value on the right: one line of the details panel. */
function DetailRow({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div className="grid grid-cols-[8rem_minmax(0,1fr)] items-start gap-2 px-3 py-0.5">
      <span
        className="truncate pt-2 text-[13px] font-medium text-muted"
        title={label}
      >
        {label}
      </span>
      <div className="min-w-0">{children}</div>
    </div>
  );
}

/**
 * The inline "Add subtask": a click opens a one-line input, Enter creates the sub-task and keeps
 * the input open for the next one, Escape closes it. The full form stays behind "Add a child issue".
 */
function SubtaskAdder({
  listId,
  parentId,
  sprintId,
}: {
  listId: string;
  parentId: string;
  sprintId?: string | null;
}) {
  const t = useTranslations('issue');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const create = useCreateCard();
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (open) input.current?.focus();
  }, [open]);
  const subtask = ctx.cardTypes.find((c) => c.icon === 'subtask');
  const titleSlug = subtask?.fields.find((f) => f.is_title)?.slug;
  if (!subtask || !titleSlug) return null;

  const submit = async () => {
    const value = name.trim();
    if (!value || create.isPending) return;
    try {
      const res = await create.mutateAsync({
        id: listId,
        data: {
          data: { [titleSlug]: value },
          card_type_id: subtask.id,
          parent_id: parentId,
        },
      });
      if (res.status !== 200) return;
      if (sprintId)
        await putCardSprint(res.data.id, {
          list_id: listId,
          sprint_id: sprintId,
        });
      setName('');
      await invalidateCards(qc);
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    }
  };

  if (!open)
    return (
      <button
        type="button"
        onClick={() => setOpen(true)}
        data-testid="add-subtask"
        className="mt-2 flex items-center gap-1 rounded-sm px-1 py-1 text-sm text-muted hover:bg-default-hover hover:text-foreground"
      >
        <Plus size={14} />
        {t('addSubtask')}
      </button>
    );
  return (
    <div className="mt-2 flex flex-col gap-2">
      <input
        ref={input}
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') void submit();
          if (e.key === 'Escape') {
            setName('');
            setOpen(false);
          }
        }}
        aria-label={t('subtaskName')}
        placeholder={t('subtaskName')}
        data-testid="subtask-name"
        className="h-9 w-full rounded-sm border border-accent bg-surface px-3 text-sm outline-none"
      />
      <div className="flex justify-end gap-2">
        <Button
          size="sm"
          variant="tertiary"
          onPress={() => {
            setName('');
            setOpen(false);
          }}
        >
          {t('cancel')}
        </Button>
        <Button
          size="sm"
          isDisabled={!name.trim() || create.isPending}
          onPress={() => void submit()}
        >
          {t('createButton')}
        </Button>
      </div>
    </div>
  );
}
