'use client';

import { Button, Chip, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useFormatter, useTranslations } from 'next-intl';
import {
  BarChart3,
  FileText,
  Lightbulb,
  Link2,
  PenLine,
  Workflow,
} from 'lucide-react';
import { useState } from 'react';
import {
  removeAiSettings,
  setAiSettings,
  testAiSettings,
  useGetAiSettings,
  useGetAiUsage,
} from '../../api/generated/ai/ai';
import { body, errorKind, serverMessage } from '../../lib/api';
import { Panel } from '../ui/settings';
import { DayBars } from './day-bars';
import { TextInput } from '../ui/inputs';

/**
 * The self-hosted language model behind the AI features. Without one the AI features are off
 * everywhere in the app; saving an address switches them on for everybody at once. There is no
 * API key: the model runs on the operator's own infrastructure.
 */
export function AiSettings() {
  const t = useTranslations('admin');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const settings = body(useGetAiSettings().data);
  const usage = body(useGetAiUsage().data);
  const format = useFormatter();
  const [url, setUrl] = useState<string | null>(null);
  const [name, setName] = useState<string | null>(null);
  const [busy, setBusy] = useState<'test' | 'save' | 'remove' | null>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(
    null,
  );
  if (!settings) return null;

  const form = {
    model_url: url ?? settings.model_url ?? '',
    model_name: name ?? settings.model_name ?? '',
  };
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  const reset = () => {
    setUrl(null);
    setName(null);
    setResult(null);
  };
  const refresh = () => qc.invalidateQueries();

  const test = async () => {
    setBusy('test');
    setResult(null);
    try {
      const res = await testAiSettings(form);
      if (res.status === 200)
        setResult({
          ok: res.data.ok,
          text: res.data.ok ? t('ai.testOk') : res.data.message,
        });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };
  const save = async () => {
    setBusy('save');
    try {
      await setAiSettings(form);
      reset();
      toast.success(t('saved'));
      await refresh();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };
  const remove = async () => {
    setBusy('remove');
    try {
      await removeAiSettings();
      reset();
      toast.success(t('saved'));
      await refresh();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  // The last 30 days, today last, with the days nobody used the AI as zeros.
  const days = Array.from({ length: 30 }, (_, i) => {
    const d = new Date();
    d.setUTCDate(d.getUTCDate() - (29 - i));
    return d.toISOString().slice(0, 10);
  });
  const perDay = new Map(
    (usage?.days ?? []).map((d) => [
      d.day.slice(0, 10),
      d.prompt_tokens + d.completion_tokens,
    ]),
  );

  const perAvg = new Map(
    (usage?.days ?? []).map((d) => [d.day.slice(0, 10), d.avg_ms]),
  );
  const seconds = (ms: number) =>
    ms <= 0
      ? '–'
      : `${format.number(ms / 1000, { maximumFractionDigits: ms < 10000 ? 1 : 0 })} s`;
  /** Green from 85, amber from 60, else red: what a share of good answers means. */
  const rate = (p: number): 'good' | 'ok' | 'bad' =>
    p >= 85 ? 'good' : p >= 60 ? 'ok' : 'bad';

  return (
    <div className="flex w-full flex-col gap-6" data-testid="admin-ai">
      {settings.enabled && usage && (
        <>
          <div
            className="grid grid-cols-2 gap-3 lg:grid-cols-4"
            data-testid="ai-usage"
          >
            {(
              [
                ['total', usage.total_tokens],
                ['prompt', usage.prompt_tokens],
                ['completion', usage.completion_tokens],
                ['requests', usage.requests],
              ] as const
            ).map(([key, value]) => (
              <div
                key={key}
                className="rounded-2xl border border-separator bg-surface p-5 shadow-xs"
              >
                <p className="text-sm text-muted">{t(`ai.usage.${key}`)}</p>
                <p
                  className="mt-1 text-3xl font-semibold tabular-nums tracking-tight"
                  data-testid={`ai-usage-${key}`}
                >
                  {format.number(value)}
                </p>
              </div>
            ))}
          </div>
          <div
            className="grid grid-cols-2 gap-3 lg:grid-cols-4"
            data-testid="ai-quality"
          >
            <Stat
              label={t('ai.quality.avg')}
              value={seconds(usage.avg_ms)}
              hint={t('ai.quality.slowest', {
                time: seconds(usage.slowest_ms),
              })}
              testId="ai-quality-avg"
            />
            <Stat
              label={t('ai.quality.speed')}
              value={t('ai.quality.perSecond', {
                n: format.number(usage.tokens_per_second, {
                  maximumFractionDigits: 1,
                }),
              })}
              hint={t('ai.quality.speedHint')}
              testId="ai-quality-speed"
            />
            <Stat
              label={t('ai.quality.success')}
              value={`${format.number(usage.success_rate, { maximumFractionDigits: 1 })} %`}
              hint={t('ai.quality.failed', { n: usage.failures })}
              tone={rate(usage.success_rate)}
              testId="ai-quality-success"
            />
            <Stat
              label={t('ai.quality.kept')}
              value={
                usage.kept_rate == null
                  ? '–'
                  : `${format.number(usage.kept_rate, { maximumFractionDigits: 0 })} %`
              }
              hint={
                usage.kept_rate == null
                  ? t('ai.quality.noVerdicts')
                  : t('ai.quality.verdicts', {
                      kept: usage.kept,
                      discarded: usage.discarded,
                    })
              }
              tone={usage.kept_rate == null ? undefined : rate(usage.kept_rate)}
              testId="ai-quality-kept"
            />
          </div>
          <Panel testId="ai-quality-days">
            <Panel.Header>
              <div>
                <Panel.Title>{t('ai.quality.title')}</Panel.Title>
                <Panel.Description>{t('ai.quality.note')}</Panel.Description>
              </div>
            </Panel.Header>
            <div className="px-5 pb-4 pt-4">
              <DayBars
                label={t('ai.quality.avg')}
                days={days}
                values={days.map((d) => perAvg.get(d) ?? 0)}
                testId="ai-quality-bars"
              />
            </div>
          </Panel>
          <Panel testId="ai-usage-days">
            <Panel.Header>
              <div>
                <Panel.Title>{t('ai.usageTitle')}</Panel.Title>
                <Panel.Description>
                  {usage.since
                    ? t('ai.usageSince', {
                        date: format.dateTime(new Date(usage.since), {
                          dateStyle: 'medium',
                        }),
                      })
                    : t('ai.usageNone')}
                </Panel.Description>
              </div>
            </Panel.Header>
            <div className="flex flex-col gap-3 px-5 pb-4 pt-4">
              <DayBars
                label={t('ai.usage.total')}
                days={days}
                values={days.map((d) => perDay.get(d) ?? 0)}
                testId="ai-usage-bars"
              />
              <p className="text-xs text-muted">{t('ai.usageNote')}</p>
            </div>
          </Panel>
        </>
      )}
      <div className="grid items-start gap-6 lg:grid-cols-2">
        <Panel>
          <Panel.Header>
            <div>
              <Panel.Title>{t('ai.title')}</Panel.Title>
              <Panel.Description>{t('ai.help')}</Panel.Description>
            </div>
            <Chip
              color={settings.enabled ? 'success' : 'default'}
              data-testid="ai-state"
            >
              <Chip.Label>{settings.enabled ? t('on') : t('off')}</Chip.Label>
            </Chip>
          </Panel.Header>
          <Panel.Content>
            <form
              className="flex flex-col gap-4"
              onSubmit={(e) => {
                e.preventDefault();
                void save();
              }}
            >
              <TextInput
                label={t('ai.url')}
                value={form.model_url}
                onChange={(v) => {
                  setUrl(v);
                  setResult(null);
                }}
                placeholder="http://model:8081"
                required
                maxLength={500}
              />
              <TextInput
                label={t('ai.modelName')}
                value={form.model_name}
                onChange={(v) => {
                  setName(v);
                  setResult(null);
                }}
                placeholder="work-assistant"
                maxLength={100}
              />
              <p className="text-xs text-muted">{t('ai.urlHint')}</p>
              {result && (
                <output
                  className={`rounded-lg px-3 py-2 text-sm ${result.ok ? 'bg-success/10 text-success' : 'bg-danger/10 text-danger'}`}
                  data-testid="ai-test-result"
                >
                  {result.text}
                </output>
              )}
              <div className="flex flex-wrap items-center gap-2 border-t border-separator pt-4">
                <Button
                  type="submit"
                  isDisabled={!form.model_url.trim() || busy !== null}
                  isPending={busy === 'save'}
                  data-testid="ai-save"
                >
                  {t('save')}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  isDisabled={!form.model_url.trim() || busy !== null}
                  isPending={busy === 'test'}
                  onPress={test}
                  data-testid="ai-test"
                >
                  {t('ai.test')}
                </Button>
                {settings.source === 'settings' && (
                  <Button
                    type="button"
                    variant="danger-soft"
                    className="ml-auto"
                    isDisabled={busy !== null}
                    isPending={busy === 'remove'}
                    onPress={remove}
                    data-testid="ai-remove"
                  >
                    {t('ai.remove')}
                  </Button>
                )}
              </div>
              <p className="text-xs text-muted" data-testid="ai-source">
                {t(`ai.source.${settings.source}`)}
                {settings.source === 'settings' && settings.environment_url
                  ? ` ${t('ai.environmentFallback')}`
                  : ''}
              </p>
            </form>
          </Panel.Content>
        </Panel>
        <Panel>
          <Panel.Header>
            <div>
              <Panel.Title>{t('ai.whatTitle')}</Panel.Title>
              <Panel.Description>{t('ai.whatHelp')}</Panel.Description>
            </div>
          </Panel.Header>
          <ul className="divide-y divide-separator">
            {(
              [
                ['writing', PenLine],
                ['summaries', FileText],
                ['related', Link2],
                ['suggestions', Lightbulb],
                ['reports', BarChart3],
                ['rules', Workflow],
              ] as const
            ).map(([k, Icon]) => (
              <li key={k} className="flex items-start gap-3 px-5 py-3 text-sm">
                <Icon
                  size={16}
                  className="mt-0.5 shrink-0 text-accent"
                  aria-hidden
                />
                {t(`ai.features.${k}`)}
              </li>
            ))}
          </ul>
          <div className="flex flex-col gap-2 border-t border-separator px-5 py-4 text-xs text-muted">
            <p>{t('ai.servers')}</p>
            <p>{t('ai.privacy')}</p>
            <p>{t('ai.mcp')}</p>
          </div>
        </Panel>
      </div>
    </div>
  );
}

/** One number of the quality row; the colour says whether it is good (green), so-so or poor. */
function Stat({
  label,
  value,
  hint,
  tone,
  testId,
}: {
  label: string;
  value: string;
  hint: string;
  tone?: 'good' | 'ok' | 'bad';
  testId: string;
}) {
  return (
    <div className="rounded-2xl border border-separator bg-surface p-5 shadow-xs">
      <p className="text-sm text-muted">{label}</p>
      <p
        className={`mt-1 text-3xl font-semibold tabular-nums tracking-tight ${
          tone === 'good'
            ? 'text-success'
            : tone === 'ok'
              ? 'text-warning'
              : tone === 'bad'
                ? 'text-danger'
                : ''
        }`}
        data-testid={testId}
      >
        {value}
      </p>
      <p className="mt-1 text-xs text-muted">{hint}</p>
    </div>
  );
}
