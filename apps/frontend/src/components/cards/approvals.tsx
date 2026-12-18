'use client';

import { Button, Chip, Input, ListBox, Popover, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Check, Plus, Undo2, X } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  decideApproval,
  getListCardApprovalsQueryKey,
  requestCardApproval,
  useListCardApprovals,
  withdrawApproval,
} from '../../api/generated/cards/cards';
import type { ApprovalOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate, fullName } from '../../lib/format';
import { UserAvatar } from '../shell/user-avatar';
import { Panel } from '../ui/settings';

type Member = { user_id: string; first_name: string; last_name: string };

const cached = <T,>(data: T) => ({
  status: 200 as const,
  data,
  headers: new Headers(),
});

const COLOR = {
  pending: 'default',
  approved: 'success',
  declined: 'danger',
} as const;

/**
 * Approvals of an issue, as in Jira Service Management: an agent asks somebody to approve or
 * decline it; that person decides here, with a note. Nothing else about the issue is blocked.
 */
export function Approvals({
  cardId,
  canWrite,
  meId,
  members,
}: {
  cardId: string;
  canWrite: boolean;
  meId?: string;
  members: Member[];
}) {
  const t = useTranslations('approvals');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const list = body(useListCardApprovals(cardId).data);
  if (!list) return null;
  const store = (next: ApprovalOut[] | undefined) => {
    if (next)
      qc.setQueryData(getListCardApprovalsQueryKey(cardId), cached(next));
  };
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  const asked = new Set(list.map((a) => a.approver_id));
  const mine = list.find(
    (a) => a.approver_id === meId && a.status === 'pending',
  );
  if (list.length === 0 && !canWrite) return null;
  return (
    <Panel testId="issue-approvals">
      <Panel.Header className="py-3">
        <Panel.Title>{t('title')}</Panel.Title>
        {canWrite && (
          <AskPopover
            members={members.filter((m) => !asked.has(m.user_id))}
            onAsk={async (id) => {
              try {
                store(
                  body(await requestCardApproval(cardId, { approver_id: id })),
                );
                return true;
              } catch (e) {
                fail(e);
                return false;
              }
            }}
          />
        )}
      </Panel.Header>
      {list.length === 0 ? (
        <p className="px-5 py-3 text-sm text-muted">{t('none')}</p>
      ) : (
        <ul className="flex flex-col divide-y divide-separator">
          {list.map((a) => (
            <li
              key={a.id}
              className="flex flex-col gap-1.5 px-5 py-3 text-sm"
              data-testid={`approval-${a.status}`}
            >
              <div className="flex items-center gap-2">
                <UserAvatar user={nameOf(a.approver_name)} size="sm" />
                <span className="min-w-0 flex-1 truncate font-medium">
                  {a.approver_name}
                </span>
                <Chip
                  size="sm"
                  variant="soft"
                  color={COLOR[a.status as keyof typeof COLOR]}
                >
                  <Chip.Label>{t(`status.${a.status}`)}</Chip.Label>
                </Chip>
                {a.status === 'pending' &&
                  (a.approver_id === meId || canWrite) && (
                    <Button
                      isIconOnly
                      size="sm"
                      variant="ghost"
                      aria-label={t('withdraw')}
                      onPress={async () => {
                        try {
                          store(body(await withdrawApproval(a.id)));
                        } catch (e) {
                          fail(e);
                        }
                      }}
                      data-testid="approval-withdraw"
                    >
                      <Undo2 size={14} />
                    </Button>
                  )}
              </div>
              {a.comment && <p className="text-muted">“{a.comment}”</p>}
              <span className="text-xs text-muted">
                {a.decided_at
                  ? t('decidedOn', {
                      date: formatDate(a.decided_at, locale, true),
                    })
                  : t('askedBy', { name: a.requested_by_name ?? '–' })}
              </span>
            </li>
          ))}
        </ul>
      )}
      {mine && (
        <DecideBar
          onDecide={async (approved, comment) => {
            try {
              store(body(await decideApproval(mine.id, { approved, comment })));
            } catch (e) {
              fail(e);
            }
          }}
        />
      )}
    </Panel>
  );
}

const nameOf = (full: string) => {
  const [first = '', ...rest] = full.split(' ');
  return { first_name: first, last_name: rest.join(' ') };
};

/** The approver's answer: a note and the two buttons. */
function DecideBar({
  onDecide,
}: {
  onDecide: (approved: boolean, comment: string) => Promise<void>;
}) {
  const t = useTranslations('approvals');
  const [comment, setComment] = useState('');
  const [busy, setBusy] = useState(false);
  const go = async (approved: boolean) => {
    setBusy(true);
    await onDecide(approved, comment);
    setBusy(false);
  };
  return (
    <div
      className="flex flex-col gap-2 border-t border-separator bg-accent-soft/40 px-5 py-3"
      data-testid="approval-decide"
    >
      <p className="text-xs font-medium">{t('yourDecision')}</p>
      <Input
        value={comment}
        onChange={(e) => setComment(e.target.value)}
        placeholder={t('commentPlaceholder')}
        maxLength={1000}
        aria-label={t('commentPlaceholder')}
        data-testid="approval-comment"
      />
      <div className="flex gap-2">
        <Button
          size="sm"
          variant="primary"
          isPending={busy}
          onPress={() => void go(true)}
          data-testid="approval-approve"
        >
          <Check size={14} />
          {t('approve')}
        </Button>
        <Button
          size="sm"
          variant="danger-soft"
          isPending={busy}
          onPress={() => void go(false)}
          data-testid="approval-decline"
        >
          <X size={14} />
          {t('decline')}
        </Button>
      </div>
    </div>
  );
}

/** Pick the person to ask. */
function AskPopover({
  members,
  onAsk,
}: {
  members: Member[];
  onAsk: (userId: string) => Promise<boolean>;
}) {
  const t = useTranslations('approvals');
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState('');
  const shown = members.filter((m) =>
    fullName(m).toLowerCase().includes(q.trim().toLowerCase()),
  );
  return (
    <Popover isOpen={open} onOpenChange={setOpen}>
      <Button size="sm" variant="secondary" data-testid="approval-ask">
        <Plus size={14} />
        {t('ask')}
      </Button>
      <Popover.Content placement="bottom end" className="w-72">
        <Popover.Dialog>
          <Popover.Heading className="text-sm font-semibold">
            {t('askTitle')}
          </Popover.Heading>
          <Input
            ref={(el: HTMLInputElement | null) => el?.focus()}
            className="mt-3 w-full"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder={t('search')}
            aria-label={t('search')}
            data-testid="approval-search"
          />
          <ListBox
            aria-label={t('askTitle')}
            className="mt-2 max-h-56 overflow-auto"
            onAction={async (key) => {
              if (await onAsk(String(key))) setOpen(false);
            }}
          >
            {shown.map((m) => (
              <ListBox.Item
                key={m.user_id}
                id={m.user_id}
                textValue={fullName(m)}
                data-testid={`approval-person-${m.user_id}`}
              >
                <UserAvatar user={m} size="sm" />
                {fullName(m)}
              </ListBox.Item>
            ))}
          </ListBox>
          {shown.length === 0 && (
            <p className="px-2 py-3 text-xs text-muted">{t('nobody')}</p>
          )}
        </Popover.Dialog>
      </Popover.Content>
    </Popover>
  );
}
