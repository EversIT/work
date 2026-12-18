'use client';

import {
  Button,
  Chip,
  Label,
  Radio,
  RadioGroup,
  Switch,
  toast,
  Description,
} from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ExternalLink,
  Globe,
  Mail,
  Plus,
  Trash2,
  UserPlus,
  Users,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useState } from 'react';
import {
  useAddServiceDeskCustomer,
  useAddServiceDeskMailbox,
  useDeleteServiceDeskMailbox,
  useGetServiceDesk,
  useListServiceDeskCustomers,
  useListServiceDeskMailboxes,
  useRemoveServiceDeskCustomer,
  useUpdateServiceDesk,
  useUpdateServiceDeskMailbox,
} from '../../api/generated/service-desk/service-desk';
import type {
  DeskPatch,
  DeskSettings,
  ListDetail,
  MailboxOut,
} from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDuration, parseDuration } from '../../lib/duration';
import { relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { FormDialog } from '../ui/form-dialog';
import { TextAreaInput, TextInput } from '../ui/inputs';
import { EditScope, Panel, SettingsSkeleton } from '../ui/settings';

const ACCESS = ['everyone', 'customers'] as const;

/**
 * The service desk of a board: who may use its portal, how requests arrive by e-mail (the desk's
 * own address on the instance domain, or mailboxes of the customer's own mail server
 * Service Management), and who holds the customer role.
 */
export function ServiceDeskSettings({
  list,
  canEdit,
}: {
  list: ListDetail;
  canEdit: boolean;
}) {
  const desk = body(useGetServiceDesk(list.id).data);
  if (!desk) return <SettingsSkeleton />;
  return (
    <EditScope canEdit={canEdit}>
      <div className="flex flex-col gap-6" data-testid="service-desk-settings">
        {/* Keyed by the saved values, so the inputs start over from what the server has. */}
        <PortalPanel key={desk.portal_intro} desk={desk} />
        <SlaPanel
          key={`${desk.sla_first_response_minutes}-${desk.sla_resolution_minutes}`}
          desk={desk}
        />
        <EmailPanel
          key={desk.email_local ?? ''}
          desk={desk}
          canEdit={canEdit}
        />
        {canEdit && <CustomersPanel desk={desk} />}
      </div>
    </EditScope>
  );
}

function useSave(listId: string) {
  const t = useTranslations('serviceDesk');
  const qc = useQueryClient();
  const update = useUpdateServiceDesk();
  return async (data: DeskPatch) => {
    try {
      await update.mutateAsync({ id: listId, data });
      await qc.invalidateQueries();
      toast.success(t('saved'));
      return true;
    } catch (e) {
      toast.danger(
        errorKind(e) === 'conflict'
          ? t('addressTaken')
          : (serverMessage(e) ?? errorKind(e)),
      );
      return false;
    }
  };
}

function PortalPanel({ desk }: { desk: DeskSettings }) {
  const t = useTranslations('serviceDesk');
  const save = useSave(desk.list_id);
  const [intro, setIntro] = useState(desk.portal_intro);

  return (
    <Panel testId="service-desk-portal">
      <Panel.Header>
        <div>
          <Panel.Title>{t('portal')}</Panel.Title>
          <Panel.Description>{t('portalHelp')}</Panel.Description>
        </div>
        <Link
          href={routes.portalDesk(desk.list_id)}
          className="inline-flex items-center gap-1.5 text-sm font-medium text-accent hover:underline"
          data-testid="open-portal"
        >
          <ExternalLink size={14} />
          {t('openPortal')}
        </Link>
      </Panel.Header>
      <Panel.Content className="flex flex-col gap-5">
        <RadioGroup
          aria-label={t('portalAccess')}
          value={desk.portal_access}
          onChange={(v) => void save({ portal_access: v })}
          className="gap-3"
          data-testid="portal-access"
        >
          {ACCESS.map((v) => {
            const Icon = v === 'everyone' ? Globe : Users;
            return (
              <Radio
                key={v}
                value={v}
                className="rounded-xl border border-separator transition-colors data-[selected=true]:border-accent data-[selected=true]:bg-accent-soft"
                data-testid={`portal-access-${v}`}
              >
                <Radio.Content className="w-full items-start p-3">
                  <Radio.Control>
                    <Radio.Indicator />
                  </Radio.Control>
                  <span className="flex flex-col gap-1">
                    <Label className="flex items-center gap-2 self-start">
                      <Icon size={14} />
                      {t(`access.${v}.title`)}
                    </Label>
                    <span className="text-xs text-muted">
                      {t(`access.${v}.help`)}
                    </span>
                  </span>
                </Radio.Content>
              </Radio>
            );
          })}
        </RadioGroup>
        <div className="flex flex-col gap-2">
          <TextAreaInput
            label={t('intro')}
            value={intro}
            onChange={setIntro}
            maxLength={2000}
            rows={3}
            placeholder={t('introPlaceholder')}
          />
          <Button
            size="sm"
            className="self-end"
            isDisabled={intro.trim() === desk.portal_intro}
            onPress={() => void save({ portal_intro: intro })}
            data-testid="save-intro"
          >
            {t('save')}
          </Button>
        </div>
      </Panel.Content>
    </Panel>
  );
}

/** The service level targets: how fast agents should first answer and how fast they should resolve. */
function SlaPanel({ desk }: { desk: DeskSettings }) {
  const t = useTranslations('serviceDesk');
  const save = useSave(desk.list_id);
  const show = (m?: number | null) => (m ? formatDuration(m) : '');
  const [first, setFirst] = useState(show(desk.sla_first_response_minutes));
  const [resolution, setResolution] = useState(
    show(desk.sla_resolution_minutes),
  );
  // Empty means no target; otherwise it has to be a duration like "4h" or "2d".
  const minutes = (v: string) => (v.trim() ? parseDuration(v) : 0);
  const a = minutes(first);
  const b = minutes(resolution);
  const invalid = a === null || b === null;
  const changed =
    a !== (desk.sla_first_response_minutes ?? 0) ||
    b !== (desk.sla_resolution_minutes ?? 0);
  return (
    <Panel testId="service-desk-sla">
      <Panel.Header>
        <div>
          <Panel.Title>{t('sla')}</Panel.Title>
          <Panel.Description>{t('slaHelp')}</Panel.Description>
        </div>
      </Panel.Header>
      <Panel.Content className="flex flex-col gap-4">
        <div className="grid gap-4 sm:grid-cols-2">
          <TextInput
            label={t('slaFirst')}
            value={first}
            onChange={setFirst}
            placeholder={t('slaPlaceholder')}
            name="sla-first"
          />
          <TextInput
            label={t('slaResolution')}
            value={resolution}
            onChange={setResolution}
            placeholder={t('slaPlaceholder')}
            name="sla-resolution"
          />
        </div>
        {invalid && (
          <p className="text-xs text-danger" role="alert">
            {t('slaInvalid')}
          </p>
        )}
        <Button
          size="sm"
          className="self-end"
          isDisabled={invalid || !changed}
          onPress={() =>
            void save({
              sla_first_response_minutes: a ?? 0,
              sla_resolution_minutes: b ?? 0,
            })
          }
          data-testid="save-sla"
        >
          {t('save')}
        </Button>
      </Panel.Content>
    </Panel>
  );
}

function EmailPanel({
  desk,
  canEdit,
}: {
  desk: DeskSettings;
  canEdit: boolean;
}) {
  const t = useTranslations('serviceDesk');
  const save = useSave(desk.list_id);
  const [local, setLocal] = useState(desk.email_local ?? '');
  const domain = desk.email_domain;

  return (
    <Panel testId="service-desk-email">
      <Panel.Header>
        <div>
          <Panel.Title>{t('email')}</Panel.Title>
          <Panel.Description>{t('emailHelp')}</Panel.Description>
        </div>
      </Panel.Header>
      <Panel.Content className="flex flex-col gap-5">
        {!desk.mail_enabled && (
          <p className="rounded-lg bg-warning/10 px-4 py-3 text-sm text-foreground">
            {t('noOutgoingMail')}
          </p>
        )}

        <section className="flex flex-col gap-2">
          <h3 className="text-sm font-semibold">{t('ownAddress')}</h3>
          {domain ? (
            <>
              <p className="text-xs text-muted">{t('ownAddressHelp')}</p>
              <div className="flex flex-wrap items-end gap-2">
                <div className="min-w-48 flex-1">
                  <TextInput
                    label={t('localPart')}
                    value={local}
                    onChange={(v) => setLocal(v.toLowerCase())}
                    maxLength={63}
                    placeholder="support"
                  />
                </div>
                <span className="pb-2 text-sm text-muted">@{domain}</span>
                <Button
                  size="sm"
                  isDisabled={local.trim() === (desk.email_local ?? '')}
                  onPress={() => void save({ email_local: local.trim() })}
                  data-testid="save-address"
                >
                  {t('save')}
                </Button>
              </div>
              {desk.email_address ? (
                <p className="text-sm" data-testid="desk-address">
                  <Mail size={14} className="mr-1.5 inline text-muted" />
                  {t('receivesAt')}{' '}
                  <span className="font-medium">{desk.email_address}</span>
                </p>
              ) : (
                <p className="text-xs text-muted">{t('noAddress')}</p>
              )}
            </>
          ) : (
            <p className="rounded-lg bg-default px-4 py-3 text-xs text-muted">
              {t.rich('noDomain', {
                code: (c) => <code className="font-mono">{c}</code>,
              })}
            </p>
          )}
        </section>

        <Switch
          isSelected={desk.email_open}
          onChange={(v) => void save({ email_open: v })}
          data-testid="email-open"
        >
          <Switch.Content>
            <Switch.Control>
              <Switch.Thumb />
            </Switch.Control>
            <Label>{t('emailOpen')}</Label>
          </Switch.Content>
          <Description>{t('emailOpenHelp')}</Description>
        </Switch>

        {canEdit && <Mailboxes desk={desk} />}
      </Panel.Content>
    </Panel>
  );
}

function Mailboxes({ desk }: { desk: DeskSettings }) {
  const t = useTranslations('serviceDesk');
  const locale = useLocale();
  const qc = useQueryClient();
  const boxes = body(useListServiceDeskMailboxes(desk.list_id).data) ?? [];
  const add = useAddServiceDeskMailbox();
  const update = useUpdateServiceDeskMailbox();
  const del = useDeleteServiceDeskMailbox();
  const [adding, setAdding] = useState(false);
  const [tls, setTls] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const fail = (e: unknown) => toast.danger(serverMessage(e) ?? errorKind(e));

  const status = (m: MailboxOut) => {
    if (!m.enabled) return t('mailboxOff');
    if (m.last_error) return m.last_error;
    if (m.last_checked_at)
      return t('lastChecked', {
        when: relativeTime(m.last_checked_at, locale),
      });
    return t('notCheckedYet');
  };

  return (
    <section className="flex flex-col gap-2" data-testid="mailboxes">
      <div className="flex items-center justify-between gap-2">
        <div>
          <h3 className="text-sm font-semibold">{t('mailboxes')}</h3>
          <p className="text-xs text-muted">{t('mailboxesHelp')}</p>
        </div>
        {desk.mailboxes_available && (
          <Button
            size="sm"
            variant="secondary"
            onPress={() => {
              setError(null);
              setTls(true);
              setAdding(true);
            }}
            data-testid="add-mailbox"
          >
            <Plus size={14} />
            {t('connectMailbox')}
          </Button>
        )}
      </div>
      {!desk.mailboxes_available && (
        <p className="rounded-lg bg-default px-4 py-3 text-xs text-muted">
          {t.rich('noEncryptionKey', {
            code: (c) => <code className="font-mono">{c}</code>,
          })}
        </p>
      )}
      {boxes.length > 0 && (
        <ul className="divide-y divide-separator overflow-hidden rounded-xl border border-separator">
          {boxes.map((m) => (
            <li
              key={m.id}
              className="flex items-center gap-3 px-4 py-3"
              data-testid="mailbox-row"
            >
              <Mail size={16} className="shrink-0 text-muted" />
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium">{m.address}</p>
                <p className="truncate text-xs text-muted">
                  {m.username} · {m.host}:{m.port} · {m.folder}
                </p>
                <p
                  className={`truncate text-xs ${m.enabled && m.last_error ? 'text-danger' : 'text-muted'}`}
                  title={m.last_error ?? undefined}
                >
                  {status(m)}
                </p>
              </div>
              <Switch
                aria-label={`${t('mailboxEnabled')}: ${m.address}`}
                isSelected={m.enabled}
                isDisabled={update.isPending}
                onChange={async (v) => {
                  try {
                    await update.mutateAsync({
                      id: m.id,
                      data: { enabled: v },
                    });
                    await qc.invalidateQueries();
                  } catch (e) {
                    fail(e);
                  }
                }}
              >
                <Switch.Content>
                  <Switch.Control>
                    <Switch.Thumb />
                  </Switch.Control>
                </Switch.Content>
              </Switch>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('removeMailbox')}
                onPress={async () => {
                  try {
                    await del.mutateAsync({ id: m.id });
                    await qc.invalidateQueries();
                  } catch (e) {
                    fail(e);
                  }
                }}
              >
                <Trash2 size={14} />
              </Button>
            </li>
          ))}
        </ul>
      )}
      {adding && (
        <FormDialog
          isOpen
          onClose={() => setAdding(false)}
          title={t('connectMailbox')}
          submitLabel={t('connect')}
          isPending={add.isPending}
          error={error}
          onSubmit={async (f) => {
            setError(null);
            const port = Number(f.get('port') || 993);
            try {
              await add.mutateAsync({
                id: desk.list_id,
                data: {
                  address: String(f.get('address') ?? ''),
                  host: String(f.get('host') ?? ''),
                  port: Number.isFinite(port) ? port : 993,
                  tls,
                  username: String(f.get('username') ?? ''),
                  password: String(f.get('password') ?? ''),
                  folder: String(f.get('folder') ?? '') || 'INBOX',
                },
              });
              await qc.invalidateQueries();
              setAdding(false);
              toast.success(t('mailboxConnected'));
            } catch (e) {
              setError(
                errorKind(e) === 'conflict'
                  ? t('mailboxExists')
                  : (serverMessage(e) ?? errorKind(e)),
              );
            }
          }}
        >
          <p className="text-xs text-muted">{t('connectHelp')}</p>
          <TextInput
            label={t('mailboxAddress')}
            name="address"
            type="email"
            required
            placeholder="support@example.com"
          />
          <div className="grid grid-cols-[minmax(0,1fr)_7rem] gap-3">
            <TextInput
              label={t('imapHost')}
              name="host"
              required
              placeholder="imap.example.com"
            />
            <TextInput
              label={t('port')}
              name="port"
              type="number"
              defaultValue="993"
            />
          </div>
          <Switch isSelected={tls} onChange={setTls}>
            <Switch.Content>
              <Switch.Control>
                <Switch.Thumb />
              </Switch.Control>
              <Label>{t('tls')}</Label>
            </Switch.Content>
          </Switch>
          <TextInput
            label={t('username')}
            name="username"
            required
            maxLength={254}
          />
          <TextInput
            label={t('password')}
            name="password"
            type="password"
            required
            maxLength={1000}
          />
          <TextInput
            label={t('folder')}
            name="folder"
            defaultValue="INBOX"
            maxLength={200}
          />
        </FormDialog>
      )}
    </section>
  );
}

function CustomersPanel({ desk }: { desk: DeskSettings }) {
  const t = useTranslations('serviceDesk');
  const qc = useQueryClient();
  const customers = body(useListServiceDeskCustomers(desk.list_id).data) ?? [];
  const add = useAddServiceDeskCustomer();
  const remove = useRemoveServiceDeskCustomer();
  const [email, setEmail] = useState('');
  const fail = (e: unknown) => toast.danger(serverMessage(e) ?? errorKind(e));

  return (
    <Panel testId="service-desk-customers">
      <Panel.Header>
        <div>
          <Panel.Title>{t('customers')}</Panel.Title>
          <Panel.Description>
            {t('customersHelp', { count: customers.length })}
          </Panel.Description>
        </div>
      </Panel.Header>
      {desk.portal_access === 'everyone' && (
        <p className="mx-5 mb-3 rounded-lg bg-default px-4 py-3 text-xs text-muted">
          {t('customersOpenHint')}
        </p>
      )}
      {customers.length > 0 && (
        <ul
          className="divide-y divide-separator border-t border-separator"
          data-testid="customer-list"
        >
          {customers.map((c) => (
            <li key={c.user_id} className="flex items-center gap-3 px-5 py-3">
              <span className="flex size-8 items-center justify-center rounded-full bg-default text-xs font-semibold text-muted">
                {c.name.slice(0, 2).toUpperCase()}
              </span>
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium">{c.name}</p>
                <p className="truncate text-xs text-muted">{c.email}</p>
              </div>
              <Chip size="sm">
                <Chip.Label>{t('customerRole')}</Chip.Label>
              </Chip>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('removeCustomer')}
                onPress={async () => {
                  try {
                    await remove.mutateAsync({
                      id: desk.list_id,
                      userId: c.user_id,
                    });
                    await qc.invalidateQueries();
                  } catch (e) {
                    fail(e);
                  }
                }}
              >
                <Trash2 size={14} />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="flex flex-wrap items-end gap-2 border-t border-separator px-5 py-4"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!email.trim()) return;
          try {
            await add.mutateAsync({
              id: desk.list_id,
              data: { email: email.trim() },
            });
            setEmail('');
            await qc.invalidateQueries();
            toast.success(t('customerAdded'));
          } catch (err) {
            fail(err);
          }
        }}
      >
        <div className="min-w-48 flex-1">
          <TextInput
            label={t('addCustomer')}
            type="email"
            value={email}
            onChange={setEmail}
            placeholder="name@example.com"
          />
        </div>
        <Button
          type="submit"
          size="sm"
          isPending={add.isPending}
          data-testid="add-customer"
        >
          <UserPlus size={14} />
          {t('add')}
        </Button>
      </form>
    </Panel>
  );
}
