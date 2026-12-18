'use client';

import { Chip, ProgressBar } from '@heroui/react';
import { ExternalLink, Globe, Mail } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useGetCardServiceRequest } from '../../api/generated/service-desk/service-desk';
import type { RequestOut, SlaGoal } from '../../api/generated/model';
import { body } from '../../lib/api';
import { formatDuration } from '../../lib/duration';
import { minutesLeft, slaState } from '../../lib/sla';
import { routes } from '../../lib/routes';
import { Panel } from '../ui/settings';
import { useNow } from '../ui/use-now';

/** Who raised a service desk request, or nothing for an ordinary issue. */
export function useServiceRequest(
  cardId: string,
  enabled: boolean,
): RequestOut | null {
  const res = useGetCardServiceRequest(cardId, { query: { enabled } });
  return (enabled && body(res.data)) || null;
}

/**
 * The reporter of a service desk request, in the issue's sidebar: who asked, how (portal or
 * e-mail), and where they follow it. Agents answer them with "Reply to customer" in the activity.
 */
export function ServiceRequestPanel({
  request,
  issueKey,
}: {
  request: RequestOut;
  issueKey: string;
}) {
  const t = useTranslations('serviceRequest');
  const Icon = request.channel === 'email' ? Mail : Globe;
  return (
    <Panel testId="service-request">
      <Panel.Header className="py-3">
        <Panel.Title>{t('title')}</Panel.Title>
        <Chip size="sm" variant="soft">
          <Icon size={12} />
          <Chip.Label>{t(`channel.${request.channel}`)}</Chip.Label>
        </Chip>
      </Panel.Header>
      <div className="flex flex-col gap-1 px-5 py-3 text-sm">
        <span className="font-medium text-foreground">
          {request.reporter_name || request.reporter_email}
        </span>
        <a
          className="truncate text-muted hover:underline"
          href={`mailto:${request.reporter_email}`}
        >
          {request.reporter_email}
        </a>
        {!request.reporter_id && (
          <span className="text-xs text-muted">{t('noAccount')}</span>
        )}
        <Link
          href={routes.portalRequest(issueKey)}
          className="mt-2 inline-flex items-center gap-1 text-xs text-accent hover:underline"
          data-testid="open-in-portal"
        >
          <ExternalLink size={12} />
          {t('openInPortal')}
        </Link>
      </div>
      {(request.first_response || request.resolution) && (
        <div
          className="flex flex-col gap-3 border-t border-separator px-5 py-3"
          data-testid="service-request-sla"
        >
          <Goal
            label={t('sla.firstResponse')}
            goal={request.first_response}
            since={request.created_at}
            testId="sla-first-response"
          />
          <Goal
            label={t('sla.resolution')}
            goal={request.resolution}
            since={request.created_at}
            testId="sla-resolution"
          />
        </div>
      )}
    </Panel>
  );
}

const FILL = {
  met: 'bg-success',
  metLate: 'bg-warning',
  running: 'bg-accent',
  breached: 'bg-danger',
} as const;

const COLOR = {
  met: 'success',
  metLate: 'warning',
  running: 'default',
  breached: 'danger',
} as const;

/** One service level target: how far along it is, and whether it was kept. */
function Goal({
  label,
  goal,
  since,
  testId,
}: {
  label: string;
  goal: SlaGoal | null | undefined;
  since: string;
  testId: string;
}) {
  const t = useTranslations('serviceRequest.sla');
  const now = useNow();
  if (!goal) return null;
  const state = slaState(goal, now);
  const total = goal.target_minutes;
  const used = goal.met_at
    ? (Date.parse(goal.met_at) - Date.parse(since)) / 60_000
    : (now - Date.parse(since)) / 60_000;
  const left = minutesLeft(goal, now);
  const text =
    state === 'running'
      ? t('left', { time: formatDuration(Math.max(1, left)) })
      : state === 'breached'
        ? t('over', { time: formatDuration(Math.max(1, -left)) })
        : t(state);
  return (
    <div className="flex flex-col gap-1.5" data-testid={testId}>
      <div className="flex items-center justify-between gap-2 text-xs">
        <span className="font-medium">{label}</span>
        <Chip
          size="sm"
          variant="soft"
          color={COLOR[state]}
          data-state={state}
          data-testid={`${testId}-state`}
        >
          <Chip.Label>{text}</Chip.Label>
        </Chip>
      </div>
      <ProgressBar
        aria-label={label}
        value={Math.min(100, Math.round((used / total) * 100))}
        size="sm"
      >
        <ProgressBar.Track>
          <ProgressBar.Fill className={FILL[state]} />
        </ProgressBar.Track>
      </ProgressBar>
      <span className="text-xs text-muted">
        {t('target', { time: formatDuration(total) })}
      </span>
    </div>
  );
}
