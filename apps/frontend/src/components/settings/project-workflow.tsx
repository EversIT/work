'use client';

import { Button, Input, Label, Switch, TextField, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  GripVertical,
  Plus,
  Trash2,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import { Fragment, useState } from 'react';
import {
  putStageTransitions,
  useCreateStage,
  useDeleteStage,
  useReorderStages,
  useUpdateStage,
} from '../../api/generated/lists/lists';
import type { ListDetail } from '../../api/generated/model';
import { errorKind, serverMessage } from '../../lib/api';
import {
  Lozenge,
  STATUS_COLORS,
  statusColor,
  statusVars,
} from '../issue/issue-ui';
import { InlinePicker } from '../ui/inline-picker';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { EditScope, Panel, Stagger, nth } from '../ui/settings';
import { SuggestStatuses } from './ai-suggest';

/** The statuses an issue moves through, in order. They are the columns of the board. */
export function ProjectWorkflow({
  list,
  canEdit,
}: {
  list: ListDetail;
  canEdit: boolean;
}) {
  const t = useTranslations('psettings');
  const ts = useTranslations('settings');
  const qc = useQueryClient();
  const create = useCreateStage();
  const update = useUpdateStage();
  const del = useDeleteStage();
  const reorder = useReorderStages();
  const [newName, setNewName] = useState('');
  // Dragging a status by its handle: which one, and the place it would land at.
  const [dragId, setDragId] = useState<string | null>(null);
  const [dropAt, setDropAt] = useState<number | null>(null);
  const refresh = () => qc.invalidateQueries();
  const fail = (e: unknown) => toast.danger(serverMessage(e) ?? errorKind(e));
  const stages = [...list.stages].sort((a, b) => a.sort_order - b.sort_order);

  const move = async (i: number, d: number) => {
    const ids = stages.map((s) => s.id);
    const [x] = ids.splice(i, 1);
    ids.splice(i + d, 0, x);
    try {
      await reorder.mutateAsync({ id: list.id, data: { ids } });
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  const dropStatus = async () => {
    const id = dragId;
    const at = dropAt;
    setDragId(null);
    setDropAt(null);
    if (!id || at === null) return;
    const ids = stages.map((s) => s.id);
    const from = ids.indexOf(id);
    ids.splice(from, 1);
    ids.splice(at > from ? at - 1 : at, 0, id);
    if (ids.join() === stages.map((s) => s.id).join()) return;
    try {
      await reorder.mutateAsync({ id: list.id, data: { ids } });
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  const placeholder = (
    <li
      aria-hidden
      data-testid="status-drop-placeholder"
      className="mx-5 my-1 h-10 rounded-lg border-2 border-dashed border-accent/60 bg-accent/5"
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault();
        void dropStatus();
      }}
    />
  );
  const patch = async (id: string, data: Record<string, unknown>) => {
    try {
      await update.mutateAsync({ id, data });
      await refresh();
    } catch (e) {
      fail(e);
    }
  };

  return (
    <EditScope canEdit={canEdit}>
      <div className="flex flex-col gap-6">
        <Panel testId="statuses">
          <Panel.Header>
            <div>
              <Panel.Title>{t('statuses')}</Panel.Title>
              <Panel.Description>{t('statusesHelp')}</Panel.Description>
            </div>
          </Panel.Header>
          <Stagger as="ul" className="divide-y divide-separator">
            {stages.map((s, i) => (
              <Fragment key={s.id}>
                {dragId && dropAt === i && placeholder}
                <li
                  style={nth(i)}
                  data-testid={`status-row-${s.name}`}
                  className={`transition-colors hover:bg-surface-secondary ${dragId === s.id ? 'opacity-40' : ''}`}
                >
                  <div
                    className="flex flex-wrap items-center gap-3 px-5 py-3"
                    onDragOver={(e) => {
                      if (!dragId) return;
                      e.preventDefault();
                      // The upper half: in front of this status, else behind it.
                      const r = e.currentTarget.getBoundingClientRect();
                      setDropAt(e.clientY < r.top + r.height / 2 ? i : i + 1);
                    }}
                    onDrop={(e) => {
                      e.preventDefault();
                      void dropStatus();
                    }}
                  >
                    {canEdit && (
                      <button
                        type="button"
                        draggable
                        tabIndex={-1}
                        aria-label={ts('dragToReorder')}
                        title={ts('dragToReorder')}
                        data-testid={`status-handle-${s.name}`}
                        className="-ml-2 cursor-grab text-muted active:cursor-grabbing"
                        onDragStart={(e) => {
                          const row = e.currentTarget.closest('li');
                          if (row) e.dataTransfer.setDragImage(row, 16, 16);
                          e.dataTransfer.setData('text/stage-id', s.id);
                          e.dataTransfer.effectAllowed = 'move';
                          setDragId(s.id);
                        }}
                        onDragEnd={() => {
                          setDragId(null);
                          setDropAt(null);
                        }}
                      >
                        <GripVertical size={16} />
                      </button>
                    )}
                    {/* The status as issues show it: what is picked is what is seen. */}
                    <Lozenge
                      color={statusColor(s, i === 0)}
                      className="w-28 shrink-0 justify-center"
                    >
                      {s.name}
                    </Lozenge>
                    <TextField
                      aria-label={ts('stageName')}
                      defaultValue={s.name}
                      maxLength={100}
                      className="min-w-40 flex-1"
                      onBlur={(e) => {
                        const v = (e.target as HTMLInputElement).value.trim();
                        if (v && v !== s.name) void patch(s.id, { name: v });
                      }}
                    >
                      <Input />
                    </TextField>
                    <div className="w-32">
                      <SimpleSelect
                        hideLabel
                        label={t('color')}
                        value={s.color}
                        options={STATUS_COLORS.map((c) => ({
                          value: c,
                          label: t(`colors.${c}`),
                        }))}
                        onChange={(v) => v && void patch(s.id, { color: v })}
                      />
                    </div>
                    <Switch
                      isSelected={s.is_completed}
                      aria-label={`${ts('completes')}: ${s.name}`}
                      isDisabled={!canEdit}
                      onChange={(v) => void patch(s.id, { is_completed: v })}
                    >
                      <Switch.Content>
                        <Switch.Control>
                          <Switch.Thumb />
                        </Switch.Control>
                        <Label>{ts('completes')}</Label>
                      </Switch.Content>
                    </Switch>
                    <div className="flex">
                      <Button
                        isIconOnly
                        size="sm"
                        variant="ghost"
                        aria-label={ts('moveUp')}
                        isDisabled={i === 0}
                        onPress={() => move(i, -1)}
                      >
                        <ArrowUp size={14} />
                      </Button>
                      <Button
                        isIconOnly
                        size="sm"
                        variant="ghost"
                        aria-label={ts('moveDown')}
                        isDisabled={i === stages.length - 1}
                        onPress={() => move(i, 1)}
                      >
                        <ArrowDown size={14} />
                      </Button>
                      <Button
                        isIconOnly
                        size="sm"
                        variant="ghost"
                        aria-label={ts('deleteStage')}
                        onPress={async () => {
                          try {
                            await del.mutateAsync({ id: s.id });
                            await refresh();
                          } catch (err) {
                            toast.danger(
                              errorKind(err) === 'conflict'
                                ? ts('stageInUse')
                                : (serverMessage(err) ?? errorKind(err)),
                            );
                          }
                        }}
                      >
                        <Trash2 size={14} />
                      </Button>
                    </div>
                  </div>
                </li>
              </Fragment>
            ))}
            {dragId && dropAt === stages.length && placeholder}
          </Stagger>
          <form
            className="flex items-end gap-2 border-t border-separator px-5 py-4"
            onSubmit={async (e) => {
              e.preventDefault();
              if (!newName.trim()) return;
              try {
                await create.mutateAsync({
                  id: list.id,
                  data: { name: newName.trim() },
                });
                setNewName('');
                await refresh();
              } catch (err) {
                fail(err);
              }
            }}
          >
            <div className="flex-1">
              <TextInput
                label={ts('newStage')}
                value={newName}
                onChange={setNewName}
                maxLength={100}
              />
            </div>
            <Button type="submit" variant="secondary">
              <Plus size={14} />
              {ts('add')}
            </Button>
          </form>
        </Panel>
        <Panel testId="transitions">
          <Panel.Header>
            <div>
              <Panel.Title>{t('transitions')}</Panel.Title>
              <Panel.Description>{t('transitionsHelp')}</Panel.Description>
            </div>
          </Panel.Header>
          <ul className="divide-y divide-separator">
            {stages.map((s) => (
              <li
                key={s.id}
                className="grid grid-cols-[minmax(8rem,12rem)_auto_minmax(0,1fr)] items-center gap-3 px-5 py-2.5"
                data-testid={`transition-${s.name}`}
              >
                <span className="min-w-0">
                  <Lozenge color={statusColor(s, stages[0]?.id === s.id)}>
                    {s.name}
                  </Lozenge>
                </span>
                <ArrowRight size={14} className="text-muted" aria-hidden />
                <InlinePicker
                  label={t('transitionsFrom', { status: s.name })}
                  multiple
                  empty={t('anyStatus')}
                  value={s.next ?? []}
                  options={stages
                    .filter((o) => o.id !== s.id)
                    .map((o) => ({
                      value: o.id,
                      label: o.name,
                      lead: (
                        <span
                          className="size-2.5 shrink-0 rounded-full border border-(--pill-fg) bg-(--pill-bg)"
                          style={statusVars(
                            statusColor(o, stages[0]?.id === o.id),
                          )}
                          aria-hidden
                        />
                      ),
                    }))}
                  onChange={async (to) => {
                    try {
                      await putStageTransitions(s.id, { to });
                      await refresh();
                    } catch (e) {
                      fail(e);
                    }
                  }}
                />
              </li>
            ))}
          </ul>
        </Panel>
        {canEdit && <SuggestStatuses list={list} />}
      </div>
    </EditScope>
  );
}
