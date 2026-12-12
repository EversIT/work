'use client';

import { SearchBox, TextInput } from '../ui/inputs';
import {
  Button,
  Chip,
  Dropdown,
  Table,
  buttonVariants,
  toast,
} from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { MoreHorizontal } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  adminEndSessions,
  adminEraseUser,
  adminUpdateUser,
  getAdminListUsersQueryKey,
  useAdminListUsers,
  useAdminUserDetail,
} from '../../api/generated/admin/admin';
import type { AdminUser } from '../../api/generated/model';
import { SidePanel } from '../ui/side-panel';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate } from '../../lib/format';

const PAGE = 50;

export function Users({ meId }: { meId: string }) {
  const t = useTranslations('admin');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const [query, setQuery] = useState('');
  const [page, setPage] = useState(0);
  const [filter, setFilter] = useState<
    'all' | 'admins' | 'disabled' | 'locked'
  >('all');
  const [open, setOpen] = useState<AdminUser | null>(null);
  const data = body(
    useAdminListUsers({
      query: query || undefined,
      limit: PAGE,
      offset: page * PAGE,
    }).data,
  );

  const act = async (
    id: string,
    patch: {
      is_instance_admin?: boolean;
      disabled?: boolean;
      unlock?: boolean;
      can_create_workspaces?: boolean;
    },
  ) => {
    try {
      await adminUpdateUser(id, patch);
      await qc.invalidateQueries();
    } catch (e) {
      toast.danger(
        errorKind(e) === 'conflict'
          ? t('users.guard')
          : (serverMessage(e) ?? te(errorKind(e))),
      );
    }
  };

  const shown = (data?.users ?? []).filter(
    (u) =>
      filter === 'all' ||
      (filter === 'admins' && u.is_instance_admin) ||
      (filter === 'disabled' && u.disabled) ||
      (filter === 'locked' && u.locked),
  );

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-3">
        <SearchBox
          label={t('users.search')}
          className="w-64"
          value={query}
          onChange={(v) => {
            setQuery(v);
            setPage(0);
          }}
          testId="admin-user-search"
        />
        <fieldset className="flex gap-1">
          <legend className="sr-only">{t('users.filter')}</legend>
          {(['all', 'admins', 'disabled', 'locked'] as const).map((f) => (
            <button
              key={f}
              type="button"
              aria-pressed={filter === f}
              onClick={() => setFilter(f)}
              data-testid={`user-filter-${f}`}
              className={`rounded-full px-3 py-1 text-sm transition-colors ${filter === f ? 'bg-accent-soft font-medium text-accent' : 'text-muted hover:bg-default'}`}
            >
              {t(`users.filters.${f}`)}
            </button>
          ))}
        </fieldset>
        {data && (
          <span className="ml-auto text-sm text-muted">
            {t('users.total', { count: data.total })}
          </span>
        )}
      </div>
      <Table>
        <Table.ScrollContainer>
          <Table.Content aria-label={t('tab.users')} data-testid="admin-users">
            <Table.Header>
              <Table.Column isRowHeader id="name">
                {t('users.name')}
              </Table.Column>
              <Table.Column id="signin">{t('users.signIn')}</Table.Column>
              <Table.Column id="status">{t('users.status')}</Table.Column>
              <Table.Column id="projects">{t('users.projects')}</Table.Column>
              <Table.Column id="joined">{t('users.joined')}</Table.Column>
              <Table.Column id="actions">
                <span className="sr-only">{t('users.actions')}</span>
              </Table.Column>
            </Table.Header>
            <Table.Body
              items={shown}
              renderEmptyState={() => (
                <div className="p-6 text-center text-muted">
                  {t('users.none')}
                </div>
              )}
            >
              {(u) => (
                <Table.Row id={u.id}>
                  <Table.Cell>
                    <button
                      type="button"
                      onClick={() => setOpen(u)}
                      className="text-left hover:underline"
                      data-testid={`user-open-${u.email}`}
                    >
                      <span className="block font-medium">
                        {u.first_name} {u.last_name}
                      </span>
                      <span className="block text-xs text-muted">
                        {u.email}
                      </span>
                    </button>
                  </Table.Cell>
                  <Table.Cell>
                    <span className="flex flex-wrap gap-1">
                      {u.has_password && (
                        <Chip size="sm">
                          <Chip.Label>{t('users.password')}</Chip.Label>
                        </Chip>
                      )}
                      {u.mfa_enabled && (
                        <Chip size="sm" color="success">
                          <Chip.Label>MFA</Chip.Label>
                        </Chip>
                      )}
                      {u.passkeys > 0 && (
                        <Chip size="sm" color="success">
                          <Chip.Label>
                            {t('users.passkeys', { count: u.passkeys })}
                          </Chip.Label>
                        </Chip>
                      )}
                      {u.sso.map((p) => (
                        <Chip key={p} size="sm">
                          <Chip.Label>{p}</Chip.Label>
                        </Chip>
                      ))}
                    </span>
                  </Table.Cell>
                  <Table.Cell>
                    <span className="flex flex-wrap gap-1">
                      {u.is_instance_admin && (
                        <Chip size="sm" color="accent">
                          <Chip.Label>{t('users.admin')}</Chip.Label>
                        </Chip>
                      )}
                      {u.can_create_workspaces && !u.is_instance_admin && (
                        <Chip size="sm" data-testid={`user-creates-${u.email}`}>
                          <Chip.Label>
                            {t('users.createsWorkspaces')}
                          </Chip.Label>
                        </Chip>
                      )}
                      {u.disabled && (
                        <Chip size="sm" color="danger">
                          <Chip.Label>{t('users.disabled')}</Chip.Label>
                        </Chip>
                      )}
                      {u.locked && (
                        <Chip size="sm" color="warning">
                          <Chip.Label>{t('users.locked')}</Chip.Label>
                        </Chip>
                      )}
                    </span>
                  </Table.Cell>
                  <Table.Cell>{u.projects}</Table.Cell>
                  <Table.Cell>{formatDate(u.created_at, locale)}</Table.Cell>
                  <Table.Cell>
                    <Dropdown>
                      <Dropdown.Trigger
                        className={buttonVariants({
                          variant: 'ghost',
                          isIconOnly: true,
                          size: 'sm',
                        })}
                        aria-label={t('users.actions')}
                        data-testid={`user-actions-${u.email}`}
                      >
                        <MoreHorizontal size={14} />
                      </Dropdown.Trigger>
                      <Dropdown.Popover>
                        <Dropdown.Menu
                          aria-label={t('users.actions')}
                          onAction={(key) => {
                            if (key === 'admin')
                              void act(u.id, {
                                is_instance_admin: !u.is_instance_admin,
                              });
                            if (key === 'disable')
                              void act(u.id, { disabled: !u.disabled });
                            if (key === 'creator')
                              void act(u.id, {
                                can_create_workspaces: !u.can_create_workspaces,
                              });
                            if (key === 'details') setOpen(u);
                            if (key === 'unlock')
                              void act(u.id, { unlock: true });
                          }}
                        >
                          <Dropdown.Item
                            id="details"
                            textValue={t('users.details')}
                          >
                            {t('users.details')}
                          </Dropdown.Item>
                          <Dropdown.Item
                            id="admin"
                            textValue={t('users.toggleAdmin')}
                            isDisabled={u.id === meId}
                          >
                            {u.is_instance_admin
                              ? t('users.removeAdmin')
                              : t('users.makeAdmin')}
                          </Dropdown.Item>
                          {!u.is_instance_admin ? (
                            <Dropdown.Item
                              id="creator"
                              textValue={t('users.toggleCreator')}
                              data-testid="user-toggle-creator"
                            >
                              {u.can_create_workspaces
                                ? t('users.revokeCreator')
                                : t('users.grantCreator')}
                            </Dropdown.Item>
                          ) : null}
                          <Dropdown.Item
                            id="disable"
                            textValue={t('users.toggleDisabled')}
                            isDisabled={u.id === meId}
                            variant={u.disabled ? undefined : 'danger'}
                          >
                            {u.disabled
                              ? t('users.enable')
                              : t('users.disable')}
                          </Dropdown.Item>
                          {u.locked ? (
                            <Dropdown.Item
                              id="unlock"
                              textValue={t('users.unlock')}
                            >
                              {t('users.unlock')}
                            </Dropdown.Item>
                          ) : null}
                        </Dropdown.Menu>
                      </Dropdown.Popover>
                    </Dropdown>
                  </Table.Cell>
                </Table.Row>
              )}
            </Table.Body>
          </Table.Content>
        </Table.ScrollContainer>
      </Table>
      {data && data.total > PAGE && (
        <div className="flex items-center justify-center gap-3 text-sm">
          <Button
            size="sm"
            variant="tertiary"
            isDisabled={page === 0}
            onPress={() => setPage(page - 1)}
          >
            {t('previous')}
          </Button>
          <span>
            {t('pageOf', {
              page: page + 1,
              pages: Math.ceil(data.total / PAGE),
            })}
          </span>
          <Button
            size="sm"
            variant="tertiary"
            isDisabled={(page + 1) * PAGE >= data.total}
            onPress={() => setPage(page + 1)}
          >
            {t('next')}
          </Button>
        </div>
      )}
      {open && (
        <UserPanel
          user={open}
          isSelf={open.id === meId}
          onClose={() => setOpen(null)}
        />
      )}
    </div>
  );
}

/** One person: where they are a member, their open sessions, what they did; sign them out. */
function UserPanel({
  user,
  isSelf,
  onClose,
}: {
  user: AdminUser;
  isSelf: boolean;
  onClose: () => void;
}) {
  const t = useTranslations('admin.users');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const q = useAdminUserDetail(user.id);
  const d = body(q.data);
  // Erasing asks right here, in the panel: the e-mail address typed again confirms it.
  const [erasing, setErasing] = useState(false);
  const [typed, setTyped] = useState('');
  const [pending, setPending] = useState(false);
  const erase = async () => {
    setPending(true);
    try {
      await adminEraseUser(user.id);
      await qc.invalidateQueries({ queryKey: getAdminListUsersQueryKey() });
      toast.success(t('detail.erased'));
      onClose();
    } catch (e) {
      toast.danger(
        errorKind(e) === 'conflict'
          ? t('detail.eraseBlocked')
          : (serverMessage(e) ?? te(errorKind(e))),
      );
    } finally {
      setPending(false);
    }
  };
  return (
    <SidePanel
      isOpen
      onClose={onClose}
      title={`${user.first_name} ${user.last_name}`}
      testId="admin-user-panel"
      focusField={false}
    >
      <div className="flex flex-col gap-6">
        <p className="text-sm text-muted">{user.email}</p>
        {d && (
          <>
            <dl className="grid grid-cols-2 gap-3 text-sm">
              {(
                [
                  ['issuesCreated', d.issues_created],
                  ['comments', d.comments],
                  ['pageEdits', d.page_edits],
                  ['apiTokens', d.api_tokens],
                ] as const
              ).map(([k, v]) => (
                <div key={k} className="rounded-xl border border-separator p-3">
                  <dt className="text-xs text-muted">{t(`detail.${k}`)}</dt>
                  <dd className="text-lg font-semibold tabular-nums">{v}</dd>
                </div>
              ))}
            </dl>
            <section className="flex flex-col gap-2">
              <h3 className="text-sm font-semibold">
                {t('detail.memberships')}
              </h3>
              <ul
                className="flex flex-col divide-y divide-separator rounded-xl border border-separator"
                data-testid="admin-user-memberships"
              >
                {d.memberships.map((m) => (
                  <li
                    key={m.project_id}
                    className="flex flex-col gap-0.5 px-3 py-2 text-sm"
                  >
                    <span className="flex items-center gap-2">
                      <span className="font-medium">{m.project_name}</span>
                      <Chip size="sm">
                        <Chip.Label>
                          {m.restricted ? t('detail.guest') : m.role}
                        </Chip.Label>
                      </Chip>
                    </span>
                    {m.workspaces.length > 0 && (
                      <span className="text-xs text-muted">
                        {m.workspaces.join(', ')}
                      </span>
                    )}
                  </li>
                ))}
                {d.memberships.length === 0 && (
                  <li className="px-3 py-2 text-sm text-muted">
                    {t('detail.noMemberships')}
                  </li>
                )}
              </ul>
            </section>
            <section className="flex flex-col gap-2">
              <div className="flex items-center justify-between">
                <h3 className="text-sm font-semibold">
                  {t('detail.sessions', { count: d.sessions.length })}
                </h3>
                {d.sessions.length > 0 && (
                  <Button
                    size="sm"
                    variant="danger-soft"
                    data-testid="admin-end-sessions"
                    onPress={async () => {
                      try {
                        await adminEndSessions(user.id);
                        await q.refetch();
                        toast.success(t('detail.signedOut'));
                      } catch (e) {
                        toast.danger(serverMessage(e) ?? te(errorKind(e)));
                      }
                    }}
                  >
                    {t('detail.endSessions')}
                  </Button>
                )}
              </div>
              <ul className="flex flex-col gap-1 text-xs text-muted">
                {d.sessions.map((x) => (
                  <li key={x.id} className="truncate">
                    {formatDate(x.created_at, locale, true)} ·{' '}
                    {x.user_agent ?? '—'}
                  </li>
                ))}
              </ul>
            </section>
            {!isSelf && (
              <section
                className="flex flex-col gap-2 rounded-xl border border-danger/30 p-3"
                data-testid="admin-erase"
              >
                <h3 className="text-sm font-semibold text-danger">
                  {t('detail.erase')}
                </h3>
                <p className="text-xs text-muted">{t('detail.eraseHelp')}</p>
                {erasing ? (
                  <>
                    <TextInput
                      label={t('detail.eraseConfirm', { email: user.email })}
                      value={typed}
                      onChange={setTyped}
                      placeholder={user.email}
                    />
                    <div className="flex justify-end gap-2">
                      <Button
                        size="sm"
                        variant="tertiary"
                        onPress={() => {
                          setErasing(false);
                          setTyped('');
                        }}
                      >
                        {t('detail.cancel')}
                      </Button>
                      <Button
                        size="sm"
                        variant="danger"
                        isPending={pending}
                        isDisabled={typed.trim() !== user.email}
                        data-testid="admin-erase-confirm"
                        onPress={erase}
                      >
                        {t('detail.erase')}
                      </Button>
                    </div>
                  </>
                ) : (
                  <Button
                    size="sm"
                    variant="danger-soft"
                    className="self-start"
                    data-testid="admin-erase-start"
                    onPress={() => setErasing(true)}
                  >
                    {t('detail.erase')}
                  </Button>
                )}
              </section>
            )}
          </>
        )}
      </div>
    </SidePanel>
  );
}
