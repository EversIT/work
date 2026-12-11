'use client';

import { Button, Chip, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ArrowLeft,
  ExternalLink,
  Headset,
  LifeBuoy,
  Mail,
  UserRound,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import {
  getGetPortalRequestQueryKey,
  getListPortalRequestsQueryKey,
  useCommentPortalRequest,
  useCreatePortalRequest,
  useGetPortalDesk,
  useGetPortalRequest,
  useListPortalDesks,
  useListPortalRequests,
} from '../../api/generated/service-desk/service-desk';
import type {
  PortalDesk,
  PortalRequestSummary,
} from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate, relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { Lozenge } from '../jira/issue-ui';
import { TextAreaInput, TextInput } from '../ui/inputs';
import { EmptyState, ListCard, SectionTitle } from '../ui/page';

/*
 * The service desk portal, as in Jira Service Management: the desks a signed-in user may ask for
 * help, a form per desk, and their own requests with the replies meant for them. Agents' internal
 * notes never reach these pages; the server leaves them out.
 */

const MAX_SUMMARY = 255;
const MAX_TEXT = 20_000;

function useFail() {
  const te = useTranslations('errors');
  return (e: unknown) => toast.danger(serverMessage(e) ?? te(errorKind(e)));
}

/** The page's frame: a soft glow in the portal's colour and a centred column. */
function PortalFrame({ children }: { children: React.ReactNode }) {
  return (
    <div className="relative isolate">
      <div
        aria-hidden
        className="pointer-events-none absolute inset-x-0 top-0 -z-10 h-72 rounded-t-xl bg-[radial-gradient(55%_100%_at_50%_0%,color-mix(in_oklab,#ff8f73_18%,transparent),transparent)]"
      />
      <div className="mx-auto flex w-full max-w-5xl flex-col gap-8 px-6 pt-10 pb-16 md:px-10">
        {children}
      </div>
    </div>
  );
}

function Loading() {
  return (
    <div className="flex justify-center p-16">
      <Spinner />
    </div>
  );
}

function BackToPortal() {
  const t = useTranslations('portal');
  return (
    <Link
      href={routes.portal()}
      className="inline-flex items-center gap-1.5 self-start text-sm text-muted hover:text-foreground"
      data-testid="portal-back"
    >
      <ArrowLeft size={14} />
      {t('back')}
    </Link>
  );
}

function StatusLozenge({ status }: { status: PortalRequestSummary['status'] }) {
  return (
    <Lozenge
      color={status.color}
      kind={status.is_completed ? 'done' : 'progress'}
    >
      {status.name}
    </Lozenge>
  );
}

/** The user's requests as a table: key, summary, desk, status, when. */
function RequestTable({
  requests,
  showDesk,
  empty,
}: {
  requests: PortalRequestSummary[];
  showDesk: boolean;
  empty: string;
}) {
  const t = useTranslations('portal');
  const locale = useLocale();
  if (requests.length === 0)
    return <EmptyState testId="portal-no-requests">{empty}</EmptyState>;
  return (
    <div className="overflow-x-auto rounded-2xl border border-separator bg-surface shadow-xs">
      <table className="w-full text-sm" data-testid="portal-requests">
        <thead>
          <tr className="border-b border-separator text-left text-xs text-muted">
            <th className="px-4 py-2.5 font-medium">{t('key')}</th>
            <th className="px-4 py-2.5 font-medium">{t('summary')}</th>
            {showDesk && (
              <th className="hidden px-4 py-2.5 font-medium md:table-cell">
                {t('desk')}
              </th>
            )}
            <th className="px-4 py-2.5 font-medium">{t('status')}</th>
            <th className="hidden px-4 py-2.5 font-medium sm:table-cell">
              {t('updated')}
            </th>
          </tr>
        </thead>
        <tbody className="divide-y divide-separator">
          {requests.map((r) => (
            <tr
              key={r.id}
              className="transition-colors hover:bg-surface-secondary"
            >
              <td className="whitespace-nowrap px-4 py-2.5 text-muted">
                {r.key}
              </td>
              <td className="px-4 py-2.5">
                <Link
                  href={routes.portalRequest(r.key)}
                  className="font-medium hover:underline"
                >
                  {r.summary}
                </Link>
              </td>
              {showDesk && (
                <td className="hidden px-4 py-2.5 text-muted md:table-cell">
                  {r.desk_name}
                </td>
              )}
              <td className="px-4 py-2.5">
                <StatusLozenge status={r.status} />
              </td>
              <td
                className="hidden whitespace-nowrap px-4 py-2.5 text-muted sm:table-cell"
                title={formatDate(r.updated_at, locale, true)}
              >
                {relativeTime(r.updated_at, locale)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function DeskCard({ desk }: { desk: PortalDesk }) {
  const t = useTranslations('portal');
  return (
    <li>
      <Link
        href={routes.portalDesk(desk.id)}
        className="flex h-full flex-col gap-2 rounded-2xl border border-separator bg-surface p-4 shadow-xs transition hover:-translate-y-0.5 hover:border-accent hover:shadow-md"
        data-testid="portal-desk"
      >
        <span className="flex items-center gap-2.5">
          <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-gradient-to-br from-[#ff8f73] to-[#e2483d] text-white">
            <Headset size={18} />
          </span>
          <span className="min-w-0 flex-1 truncate font-semibold">
            {desk.name}
          </span>
          {desk.role === 'agent' && (
            <Chip size="sm" className="shrink-0">
              <Chip.Label>{t('agent')}</Chip.Label>
            </Chip>
          )}
        </span>
        {desk.intro && (
          <p className="line-clamp-3 text-sm text-muted">{desk.intro}</p>
        )}
        {desk.email_address && (
          <span className="mt-auto flex items-center gap-1.5 truncate pt-1 text-xs text-muted">
            <Mail size={12} />
            {desk.email_address}
          </span>
        )}
      </Link>
    </li>
  );
}

/** The portal's start page: the desks open to you, and everything you asked. */
export function PortalHome() {
  const t = useTranslations('portal');
  const desks = useListPortalDesks();
  const requests = useListPortalRequests();
  const deskList = body(desks.data) ?? [];
  const requestList = body(requests.data) ?? [];

  return (
    <PortalFrame>
      <header className="flex flex-col items-center gap-3 text-center">
        <span className="flex size-12 items-center justify-center rounded-2xl bg-gradient-to-br from-[#ff8f73] to-[#e2483d] text-white shadow-lg shadow-[#e2483d]/25">
          <LifeBuoy size={24} />
        </span>
        <h1
          className="text-3xl font-bold tracking-tight"
          data-testid="portal-title"
        >
          {t('title')}
        </h1>
        <p className="max-w-lg text-muted">{t('subtitle')}</p>
      </header>

      <section>
        <SectionTitle count={deskList.length}>{t('desks')}</SectionTitle>
        {desks.isLoading ? (
          <Loading />
        ) : deskList.length === 0 ? (
          <EmptyState testId="portal-no-desks">{t('noDesks')}</EmptyState>
        ) : (
          <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {deskList.map((d) => (
              <DeskCard key={d.id} desk={d} />
            ))}
          </ul>
        )}
      </section>

      <section>
        <SectionTitle count={requestList.length}>
          {t('myRequests')}
        </SectionTitle>
        {requests.isLoading ? (
          <Loading />
        ) : (
          <RequestTable
            requests={requestList}
            showDesk
            empty={t('noRequests')}
          />
        )}
      </section>
    </PortalFrame>
  );
}

/** One desk: what it is for, the form to ask it, and what you asked it before. */
export function PortalDeskPage({ deskId }: { deskId: string }) {
  const t = useTranslations('portal');
  const router = useRouter();
  const qc = useQueryClient();
  const fail = useFail();
  const deskQuery = useGetPortalDesk(deskId, { query: { retry: false } });
  const desk = body(deskQuery.data);
  const requests = useListPortalRequests(
    { desk: deskId },
    { query: { enabled: !!desk } },
  );
  const create = useCreatePortalRequest();
  const [summary, setSummary] = useState('');
  const [description, setDescription] = useState('');

  if (deskQuery.isLoading) return <Loading />;
  if (!desk)
    return (
      <PortalFrame>
        <BackToPortal />
        <EmptyState testId="portal-desk-not-found">
          {t('deskNotFound')}
        </EmptyState>
      </PortalFrame>
    );

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!summary.trim()) return;
    try {
      const res = await create.mutateAsync({
        id: deskId,
        data: { summary: summary.trim(), description },
      });
      if (res.status !== 200) return;
      await qc.invalidateQueries({ queryKey: getListPortalRequestsQueryKey() });
      toast.success(t('sent', { key: res.data.key }));
      router.push(routes.portalRequest(res.data.key));
    } catch (err) {
      fail(err);
    }
  };

  return (
    <PortalFrame>
      <BackToPortal />
      <header className="flex items-start gap-3">
        <span className="flex size-11 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-[#ff8f73] to-[#e2483d] text-white shadow-md">
          <Headset size={22} />
        </span>
        <div className="flex min-w-0 flex-col gap-1">
          <h1
            className="text-2xl font-bold tracking-tight"
            data-testid="portal-desk-name"
          >
            {desk.name}
          </h1>
          {desk.intro && (
            <p className="whitespace-pre-wrap text-muted">{desk.intro}</p>
          )}
          {desk.email_address && (
            <p className="flex items-center gap-1.5 text-sm text-muted">
              <Mail size={14} />
              {t('writeTo', { address: desk.email_address })}
            </p>
          )}
        </div>
      </header>

      <section className="rounded-2xl border border-separator bg-surface p-5 shadow-xs">
        <h2 className="mb-4 text-base font-semibold">{t('raise')}</h2>
        <form
          onSubmit={submit}
          className="flex flex-col gap-4"
          data-testid="portal-request-form"
        >
          <div className="flex flex-col gap-1">
            <TextInput
              label={t('summaryLabel')}
              name="summary"
              value={summary}
              onChange={setSummary}
              required
              maxLength={MAX_SUMMARY}
            />
            <p className="text-xs text-muted">{t('summaryHelp')}</p>
          </div>
          <div className="flex flex-col gap-1">
            <TextAreaInput
              label={t('description')}
              name="description"
              value={description}
              onChange={setDescription}
              rows={6}
              maxLength={MAX_TEXT}
            />
            <p className="text-xs text-muted">{t('descriptionHelp')}</p>
          </div>
          <Button
            type="submit"
            className="self-start"
            isDisabled={!summary.trim() || create.isPending}
            isPending={create.isPending}
            data-testid="portal-send"
          >
            {t('send')}
          </Button>
        </form>
      </section>

      <section>
        <SectionTitle count={body(requests.data)?.length}>
          {t('myRequests')}
        </SectionTitle>
        {requests.isLoading ? (
          <Loading />
        ) : (
          <RequestTable
            requests={body(requests.data) ?? []}
            showDesk={false}
            empty={t('noRequestsHere')}
          />
        )}
      </section>
    </PortalFrame>
  );
}

/** A request as its reporter sees it: the description, the public replies, a reply box. */
export function PortalRequestPage({ issueKey }: { issueKey: string }) {
  const t = useTranslations('portal');
  const locale = useLocale();
  const qc = useQueryClient();
  const fail = useFail();
  const query = useGetPortalRequest(issueKey, { query: { retry: false } });
  const req = body(query.data);
  const desk = body(
    useGetPortalDesk(req?.desk_id ?? '', {
      query: { enabled: !!req, retry: false },
    }).data,
  );
  const comment = useCommentPortalRequest();
  const [text, setText] = useState('');

  if (query.isLoading) return <Loading />;
  if (!req)
    return (
      <PortalFrame>
        <BackToPortal />
        <EmptyState testId="portal-request-not-found">
          {t('requestNotFound')}
        </EmptyState>
      </PortalFrame>
    );

  const send = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!text.trim()) return;
    try {
      await comment.mutateAsync({ key: issueKey, data: { text } });
      setText('');
      await qc.invalidateQueries({
        queryKey: getGetPortalRequestQueryKey(issueKey),
      });
      toast.success(t('commentSent'));
    } catch (err) {
      fail(err);
    }
  };

  return (
    <PortalFrame>
      <BackToPortal />
      <header className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-2 text-sm text-muted">
          <Link
            href={routes.portalDesk(req.desk_id)}
            className="hover:text-foreground hover:underline"
          >
            {req.desk_name}
          </Link>
          <span aria-hidden>/</span>
          <span data-testid="portal-request-key">{req.key}</span>
        </div>
        <div className="flex flex-wrap items-start justify-between gap-3">
          <h1
            className="min-w-0 text-2xl font-bold tracking-tight"
            data-testid="portal-request-summary"
          >
            {req.summary}
          </h1>
          {desk?.role === 'agent' && (
            <Link
              href={routes.browse(req.key)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-separator px-3 py-1.5 text-sm hover:bg-default"
              data-testid="portal-open-in-board"
            >
              <ExternalLink size={14} />
              {t('openInBoard')}
            </Link>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-3 text-sm text-muted">
          <span data-testid="portal-request-status">
            <StatusLozenge status={req.status} />
          </span>
          <span className="flex items-center gap-1.5">
            <UserRound size={14} />
            {t('raisedBy', { name: req.reporter_name || req.reporter_email })}
          </span>
          <span title={formatDate(req.created_at, locale, true)}>
            {t('created')}: {relativeTime(req.created_at, locale)}
          </span>
        </div>
      </header>

      {req.status.is_completed && (
        <p className="rounded-lg bg-success/10 px-4 py-3 text-sm">
          {t('resolved')}
        </p>
      )}

      <section className="rounded-2xl border border-separator bg-surface p-5 shadow-xs">
        <h2 className="mb-2 text-xs font-semibold uppercase tracking-wider text-muted">
          {t('description')}
        </h2>
        <p
          className="whitespace-pre-wrap break-words text-sm leading-relaxed"
          data-testid="portal-request-description"
        >
          {req.description || (
            <span className="text-muted">{t('noDescription')}</span>
          )}
        </p>
      </section>

      <section className="flex flex-col gap-3">
        <SectionTitle count={req.comments.length}>
          {t('conversation')}
        </SectionTitle>
        {req.comments.length === 0 ? (
          <EmptyState>{t('noComments')}</EmptyState>
        ) : (
          <ListCard as="ol" testId="portal-comments">
            {req.comments.map((c) => (
              <li
                key={c.id}
                className={`flex gap-3 px-4 py-3 ${c.from_support ? 'bg-accent-soft/40' : ''}`}
                data-testid={
                  c.from_support ? 'portal-comment-support' : 'portal-comment'
                }
              >
                <span
                  className={`flex size-8 shrink-0 items-center justify-center rounded-full text-white ${
                    c.from_support
                      ? 'bg-gradient-to-br from-[#ff8f73] to-[#e2483d]'
                      : 'bg-default text-foreground'
                  }`}
                  aria-hidden
                >
                  {c.from_support ? (
                    <Headset size={15} />
                  ) : (
                    <UserRound size={15} className="text-muted" />
                  )}
                </span>
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  <div className="flex flex-wrap items-center gap-2 text-sm">
                    <span className="font-semibold">{c.author}</span>
                    <span className="text-xs text-muted">
                      {c.from_support ? t('support') : t('you')}
                    </span>
                    <span
                      className="text-xs text-muted"
                      title={formatDate(c.created_at, locale, true)}
                    >
                      · {relativeTime(c.created_at, locale)}
                    </span>
                  </div>
                  <p className="whitespace-pre-wrap break-words text-sm leading-relaxed">
                    {c.text}
                  </p>
                </div>
              </li>
            ))}
          </ListCard>
        )}
        <form
          onSubmit={send}
          className="flex flex-col gap-2"
          data-testid="portal-comment-form"
        >
          <TextAreaInput
            label={t('comment')}
            value={text}
            onChange={setText}
            rows={3}
            maxLength={MAX_TEXT}
            placeholder={t('commentPlaceholder')}
          />
          <Button
            type="submit"
            size="sm"
            className="self-end"
            isDisabled={!text.trim() || comment.isPending}
            isPending={comment.isPending}
            data-testid="portal-comment-send"
          >
            {t('commentSend')}
          </Button>
        </form>
      </section>
    </PortalFrame>
  );
}
