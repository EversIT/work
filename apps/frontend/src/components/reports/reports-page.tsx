'use client';

import { Spinner } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { useGetListBySlug } from '../../api/generated/lists/lists';
import { useGetListMetrics } from '../../api/generated/reports/reports';
import type { Metrics, Spread } from '../../api/generated/model';
import { body } from '../../lib/api';
import { Panel } from '../ui/settings';
import { GlowPage } from '../ui/page';
import { SimpleSelect } from '../ui/inputs';
import { Lines, Scatter, StackedAreas, TimeBars } from './charts';

const WINDOWS = ['30', '90', '180'] as const;

function Stat({
  label,
  value,
  hint,
  testId,
}: {
  label: string;
  value: string;
  hint?: string;
  testId: string;
}) {
  return (
    <div
      className="rounded-xl border border-separator bg-surface p-4"
      data-testid={testId}
    >
      <p className="text-xs font-medium text-muted">{label}</p>
      <p className="mt-1 text-2xl font-bold tracking-tight">{value}</p>
      {hint && <p className="mt-0.5 text-xs text-muted">{hint}</p>}
    </div>
  );
}

function Card({
  title,
  help,
  children,
  testId,
}: {
  title: string;
  help: string;
  children: React.ReactNode;
  testId?: string;
}) {
  return (
    <Panel testId={testId}>
      <Panel.Header>
        <div>
          <Panel.Title>{title}</Panel.Title>
          <Panel.Description>{help}</Panel.Description>
        </div>
      </Panel.Header>
      <div className="px-5 pt-3 pb-5">{children}</div>
    </Panel>
  );
}

/**
 * How work flows through one board: how long it takes, how much gets finished, what piles up, and
 * how sprints went. All of it is worked out from the recorded moves of each issue; nothing needs
 * to be filled in.
 */
export function ReportsPage({
  workspaceId,
  slug,
}: {
  workspaceId: string;
  slug: string;
}) {
  const t = useTranslations('flow');
  const [days, setDays] = useState<string>('90');
  const list = body(useGetListBySlug(workspaceId, slug).data);
  const q = useGetListMetrics(
    list?.id ?? '',
    { days: Number(days) },
    { query: { enabled: !!list } },
  );
  const m: Metrics | undefined = body(q.data);

  const d = (s: Spread, k: 'median' | 'p85') =>
    s[k] === null || s[k] === undefined ? '–' : t('days', { n: s[k] });
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-5xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="reports-page"
      >
        <header className="flex flex-wrap items-start gap-3">
          <div className="flex-1">
            <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
            <p className="mt-1 text-sm text-muted">{t('intro')}</p>
          </div>
          <div className="w-44">
            <SimpleSelect
              label={t('window')}
              hideLabel
              value={days}
              onChange={(v) => v && setDays(v)}
              options={WINDOWS.map((w) => ({
                value: w,
                label: t('lastDays', { n: w }),
              }))}
              testId="reports-window"
            />
          </div>
        </header>

        {!m ? (
          <div className="flex justify-center py-16">
            <Spinner />
          </div>
        ) : (
          <Body m={m} d={d} />
        )}
      </div>
    </GlowPage>
  );
}

function Body({
  m,
  d,
}: {
  m: Metrics;
  d: (s: Spread, k: 'median' | 'p85') => string;
}) {
  const t = useTranslations('flow');
  const finished = m.finished.length;
  const points = m.finished.map((f) => ({
    date: f.done_on,
    days: f.lead_days,
    key: f.key,
    title: f.title,
  }));
  const flowDays = m.flow.map((f) => f.date);
  const weekLabels = m.weeks.map((w) => w.week_start);
  const last = m.sprints.filter((s) => s.state === 'completed');
  const velocity = last.length
    ? Math.round((last.reduce((a, s) => a + s.done, 0) / last.length) * 10) / 10
    : null;
  return (
    <>
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Stat
          label={t('leadMedian')}
          value={d(m.lead, 'median')}
          hint={t('leadHint', { p: d(m.lead, 'p85') })}
          testId="stat-lead"
        />
        <Stat
          label={t('cycleMedian')}
          value={d(m.cycle, 'median')}
          hint={t('cycleHint', { p: d(m.cycle, 'p85') })}
          testId="stat-cycle"
        />
        <Stat
          label={t('finished')}
          value={String(finished)}
          hint={t('perWeek', {
            n: Math.round((finished / Math.max(1, m.days / 7)) * 10) / 10,
          })}
          testId="stat-finished"
        />
        <Stat
          label={t('velocity')}
          value={velocity === null ? '–' : String(velocity)}
          hint={t('velocityHint')}
          testId="stat-velocity"
        />
      </div>

      {finished === 0 && m.flow.every((f) => f.created === 0) ? (
        <p className="text-sm text-muted" data-testid="reports-empty">
          {t('empty')}
        </p>
      ) : (
        <>
          <Card
            title={t('leadChart')}
            help={t('leadChartHelp')}
            testId="chart-lead"
          >
            {points.length ? (
              <>
                <Scatter
                  label={t('leadChart')}
                  points={points}
                  from={flowDays[0]}
                  to={flowDays[flowDays.length - 1]}
                  median={m.lead.median ?? null}
                  p85={m.lead.p85 ?? null}
                />
                <p className="mt-2 flex gap-4 text-xs text-muted">
                  <span className="inline-flex items-center gap-1.5">
                    <i className="inline-block h-0.5 w-4 bg-accent" />
                    {t('median')}
                  </span>
                  <span className="inline-flex items-center gap-1.5">
                    <i className="inline-block h-0.5 w-4 bg-warning" />
                    {t('p85')}
                  </span>
                </p>
              </>
            ) : (
              <p className="text-sm text-muted">{t('none')}</p>
            )}
          </Card>

          <div className="grid gap-6 md:grid-cols-2">
            <Card
              title={t('throughput')}
              help={t('throughputHelp')}
              testId="chart-throughput"
            >
              <TimeBars
                label={t('throughput')}
                labels={weekLabels}
                values={m.weeks.map((w) => w.done)}
                unit={t('issues')}
              />
            </Card>
            <Card title={t('flow')} help={t('flowHelp')} testId="chart-flow">
              <Lines
                label={t('flow')}
                labels={flowDays}
                series={[
                  { name: t('open'), values: m.flow.map((f) => f.open) },
                ]}
              />
            </Card>
          </div>

          <div className="grid gap-6 md:grid-cols-2">
            <Card
              title={t('cumulative')}
              help={t('cumulativeHelp')}
              testId="chart-cumulative"
            >
              <StackedAreas
                label={t('cumulative')}
                labels={flowDays}
                names={m.statuses}
                rows={m.cfd.map((d) => d.counts)}
              />
            </Card>
            <Card
              title={t('createdResolved')}
              help={t('createdResolvedHelp')}
              testId="chart-created-resolved"
            >
              <Lines
                label={t('createdResolved')}
                labels={flowDays}
                series={[
                  {
                    name: t('created'),
                    values: running(m.flow.map((f) => f.created)),
                  },
                  {
                    name: t('resolved'),
                    values: running(m.flow.map((f) => f.done)),
                  },
                ]}
              />
              <p className="mt-2 flex gap-4 text-xs text-muted">
                <span className="inline-flex items-center gap-1.5">
                  <i className="inline-block h-0.5 w-4 bg-accent" />
                  {t('created')}
                </span>
                <span className="inline-flex items-center gap-1.5">
                  <i className="inline-block h-0.5 w-4 bg-muted" />
                  {t('resolved')}
                </span>
              </p>
            </Card>
          </div>

          <div className="grid gap-6 md:grid-cols-2">
            <Card
              title={t('sprints')}
              help={t('sprintsHelp')}
              testId="chart-sprints"
            >
              {m.sprints.length ? (
                <>
                  <TimeBarsByName
                    names={m.sprints.map((s) => s.name)}
                    committed={m.sprints.map((s) => s.committed)}
                    done={m.sprints.map((s) => s.done)}
                    label={t('sprints')}
                  />
                  <p className="mt-2 flex gap-4 text-xs text-muted">
                    <span>{t('committed')}</span>
                    <span className="text-accent">{t('doneLegend')}</span>
                  </p>
                </>
              ) : (
                <p className="text-sm text-muted">{t('noSprints')}</p>
              )}
            </Card>
            <Card
              title={t('burndown')}
              help={t('burndownHelp')}
              testId="chart-burndown"
            >
              {m.burndown ? (
                <>
                  <p className="mb-2 text-xs text-muted">{m.burndown.name}</p>
                  <Lines
                    label={t('burndown')}
                    labels={m.burndown.days.map((x) => x.date)}
                    series={[
                      {
                        name: t('remaining'),
                        values: m.burndown.days.map((x) => x.remaining ?? null),
                      },
                      {
                        name: t('ideal'),
                        values: m.burndown.days.map((x) => x.ideal),
                        dashed: true,
                      },
                    ]}
                  />
                </>
              ) : (
                <p className="text-sm text-muted">{t('noActive')}</p>
              )}
            </Card>
          </div>
          <p className="text-xs text-muted">{t('note')}</p>
        </>
      )}
    </>
  );
}

/** Running totals: 1, 0, 2 becomes 1, 1, 3. */
const running = (v: number[]) => {
  let sum = 0;
  return v.map((x) => (sum += x));
};

/** Sprint bars: names instead of dates on the hover. */
function TimeBarsByName({
  names,
  committed,
  done,
  label,
}: {
  names: string[];
  committed: number[];
  done: number[];
  label: string;
}) {
  const max = Math.max(1, ...committed, ...done);
  return (
    <ul className="flex flex-col gap-2.5" aria-label={label}>
      {names.map((n, i) => (
        <li key={n + i} className="text-xs">
          <div className="mb-1 flex justify-between">
            <span className="font-medium">{n}</span>
            <span className="text-muted">
              {done[i]} / {committed[i]}
            </span>
          </div>
          <div className="relative h-2.5 rounded-full bg-muted/20">
            <span
              className="absolute inset-y-0 left-0 rounded-full bg-muted/40"
              style={{ width: `${(committed[i] / max) * 100}%` }}
            />
            <span
              className="absolute inset-y-0 left-0 rounded-full bg-accent"
              style={{ width: `${(done[i] / max) * 100}%` }}
            />
          </div>
        </li>
      ))}
    </ul>
  );
}
