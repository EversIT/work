'use client';

import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useGetList } from '../../api/generated/lists/lists';
import { useResolveIssue } from '../../api/generated/cards/cards';
import { body } from '../../lib/api';
import { issueTitle, issueType } from '../../lib/issue';
import { routes } from '../../lib/routes';
import { IssueTypeIcon, statusColor, statusVars } from '../issue/issue-ui';
import { useWorkspaceCtx } from '../shell/workspace-context';

/** What an issue key looks like (`ACME-12`). */
export const ISSUE_KEY = /^[A-Za-z][A-Za-z0-9]{0,9}-\d{1,9}$/;

/**
 * An issue shown in a text as a card, like Confluence's Jira macro: type, key, title and status.
 * It is read when shown, so it is never out of date; a key that is unknown, or an issue the reader
 * may not see, shows as a plain note.
 */
export function IssueEmbed({
  issueKey,
  link = true,
}: {
  issueKey: string;
  /** Off in the editor, where a click must not leave the page. */
  link?: boolean;
}) {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const key = issueKey.trim().toUpperCase();
  const valid = ISSUE_KEY.test(key);
  const q = useResolveIssue(key, { query: { enabled: valid, retry: false } });
  const card = body(q.data);
  const placement = card?.lists[0];
  const list = body(
    useGetList(placement?.list_id ?? '', {
      query: { enabled: !!placement },
    }).data,
  );
  if (!valid || (!q.isPending && !card))
    return (
      <p
        className="my-2 rounded-xl border border-dashed border-separator px-3 py-2 text-sm text-muted"
        data-testid="issue-embed-missing"
      >
        {t('issueMissing', { key: issueKey || '—' })}
      </p>
    );
  if (!card)
    return (
      <div className="my-2 h-12 animate-pulse rounded-xl bg-surface-secondary" />
    );
  const type = issueType(card, ctx.cardTypes);
  const stages = list?.stages ?? [];
  const stage = stages.find((s) => s.id === placement?.list_stage_id);
  const first = stages[0]?.id === stage?.id;
  const Wrapper = link ? Link : 'div';
  const props = link ? { href: routes.browse(card.key) } : {};
  return (
    <Wrapper
      {...(props as { href: string })}
      className="my-2 flex items-center gap-3 rounded-xl border border-separator bg-surface px-3 py-2 !no-underline shadow-xs transition hover:border-accent"
      data-testid="issue-embed"
    >
      <IssueTypeIcon icon={type?.icon} color={type?.color} title={type?.name} />
      <span className="shrink-0 text-xs font-medium text-muted">
        {card.key}
      </span>
      <span className="min-w-0 flex-1 truncate text-sm font-medium text-foreground">
        {issueTitle(card, ctx.cardTypes)}
      </span>
      {stage && (
        <span
          className="shrink-0 rounded-md bg-(--pill-bg) px-2 py-0.5 text-[11px] font-semibold uppercase tracking-wide text-(--pill-fg)"
          style={statusVars(statusColor(stage, first))}
        >
          {stage.name}
        </span>
      )}
    </Wrapper>
  );
}
