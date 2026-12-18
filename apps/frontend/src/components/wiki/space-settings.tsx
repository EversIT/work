'use client';

import { Button, Chip, Label, Radio, RadioGroup, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Globe,
  Info,
  LayoutTemplate,
  Lock,
  ShieldCheck,
  Trash2,
  UserPlus,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { notFound, useRouter } from 'next/navigation';
import { useState } from 'react';
import type { WikiSpaceOut } from '../../api/generated/model';
import {
  createWikiSpaceInvite,
  useDeleteWikiPageTemplate,
  useDeleteWikiSpace,
  useDeleteWikiSpaceGrant,
  useListWikiPageTemplates,
  useListWikiSpaceGrants,
  usePutWikiSpaceGrant,
  useUpdateWikiSpace,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate, fullName } from '../../lib/format';
import { useMembers } from '../../lib/hooks';
import { routes } from '../../lib/routes';
import { builtInTemplates } from '../../lib/wiki-templates';
import { InviteDialog } from '../settings/invite-dialog';
import { SettingsShell, type NavGroup } from '../settings/settings-shell';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { UserAvatar } from '../shell/user-avatar';
import { confirmAction } from '../ui/confirm-bar';
import { SimpleSelect, TextAreaInput, TextInput } from '../ui/inputs';
import { LogoField } from '../ui/logo-field';
import { SpaceAvatar } from './space-avatar';
import {
  EditScope,
  Panel,
  SettingsRow,
  Stagger,
  UnsavedBar,
} from '../ui/settings';
import { refreshWiki, useWikiSpaces } from './wiki-api';
import { WIKI_SPACE_SECTIONS } from '../../lib/sections';

const SECTIONS = WIKI_SPACE_SECTIONS;
type Section = (typeof SECTIONS)[number];
const ICON = {
  details: Info,
  permissions: ShieldCheck,
  templates: LayoutTemplate,
} as const;
const ROLES = ['viewer', 'member', 'admin'];

/**
 * The settings of one wiki space, reached from the gear in the wiki and the space's sidebar, as in
 * A space's settings: its details, who may read and write it, and its templates.
 */
export function WikiSpaceSettings({
  spaceKey,
  segment,
}: {
  spaceKey: string;
  segment?: string;
}) {
  const section = (segment ?? 'details') as Section;
  if (!SECTIONS.includes(section)) notFound();
  const t = useTranslations('wikiSettings');
  const ctx = useWorkspaceCtx();
  const { space } = useWikiSpaces(ctx.workspaceId, spaceKey);
  const item = (s: Section) => ({
    id: s,
    href: routes.wikiSpaceSettings(spaceKey, s === 'details' ? undefined : s),
    icon: ICON[s],
    label: t(`nav.${s}`),
    testId: `wiki-settings-${s}`,
  });
  const groups: NavGroup[] = [
    { label: t('group.space'), items: [item('details'), item('permissions')] },
    { label: t('group.content'), items: [item('templates')] },
  ];
  return (
    <SettingsShell
      scope="space"
      back={{
        href: routes.wikiSpace(spaceKey),
        label: t('back'),
        testId: 'back-to-space',
      }}
      identity={{
        initials: spaceKey.slice(0, 2),
        name: space?.name ?? '…',
        caption: t('title'),
      }}
      groups={groups}
      activeId={section}
      trail={`${space?.name ?? ''} / ${t('title')}`}
      page={{
        icon: ICON[section],
        title: t(`page.${section}.title`),
        description: t(`page.${section}.description`),
      }}
      ready={!!space}
    >
      {space && !space.can_admin && (
        <p
          className="mb-4 rounded-xl border border-separator bg-surface-secondary px-4 py-3 text-sm text-muted"
          data-testid="wiki-settings-readonly"
        >
          {t('adminOnly')}
        </p>
      )}
      {space && (
        <EditScope canEdit={space.can_admin}>
          {section === 'details' && <Details space={space} />}
          {section === 'permissions' && <Permissions space={space} />}
          {section === 'templates' && <Templates space={space} />}
        </EditScope>
      )}
    </SettingsShell>
  );
}

function useFail() {
  const te = useTranslations('errors');
  return (e: unknown) => toast.danger(serverMessage(e) ?? te(errorKind(e)));
}

function Details({ space }: { space: WikiSpaceOut }) {
  const t = useTranslations('wikiSettings');
  const locale = useLocale();
  const qc = useQueryClient();
  const router = useRouter();
  const fail = useFail();
  const update = useUpdateWikiSpace();
  const del = useDeleteWikiSpace();
  const [name, setName] = useState<string | null>(null);
  const [description, setDescription] = useState<string | null>(null);
  const dirty =
    (name !== null && name.trim() !== '' && name !== space.name) ||
    (description !== null && description !== space.description);
  const discard = () => {
    setName(null);
    setDescription(null);
  };
  const save = async () => {
    try {
      await update.mutateAsync({
        id: space.id,
        data: {
          name: name ?? undefined,
          description: description ?? undefined,
        },
      });
      await refreshWiki(qc);
      discard();
      toast.success(t('saved'));
    } catch (e) {
      fail(e);
    }
  };
  return (
    <div className="flex flex-col gap-6">
      <Panel>
        <SettingsRow label={t('name')} help={t('nameHelp')}>
          <TextInput
            label={t('name')}
            hideLabel
            value={name ?? space.name}
            onChange={setName}
            maxLength={100}
          />
        </SettingsRow>
        <SettingsRow label={t('logo')} help={t('logoHelp')}>
          <LogoField
            workspaceId={space.workspace_id}
            kind="wiki_space"
            id={space.id}
            canEdit={space.can_admin}
            fallback={
              <SpaceAvatar spaceKey={space.key} className="size-14 text-lg" />
            }
          />
        </SettingsRow>
        <SettingsRow label={t('description')} help={t('descriptionHelp')}>
          <TextAreaInput
            label={t('description')}
            hideLabel
            value={description ?? space.description}
            onChange={setDescription}
            maxLength={2000}
          />
        </SettingsRow>
        <SettingsRow label={t('key')} help={t('keyHelp')}>
          <code className="inline-block rounded-md bg-default px-2.5 py-1 font-mono text-sm">
            {space.key}
          </code>
        </SettingsRow>
        <SettingsRow label={t('created')}>
          <p className="text-sm">
            {formatDate(space.created_at, locale, true)}
          </p>
        </SettingsRow>
      </Panel>

      {space.can_admin && (
        <Panel tone="danger" testId="danger-zone">
          <SettingsRow label={t('deleteTitle')} help={t('deleteHelp')}>
            <Button
              variant="danger-soft"
              data-testid="delete-wiki-space"
              isPending={del.isPending}
              onPress={async () => {
                if (
                  !(await confirmAction(
                    t('confirmDelete', { name: space.name }),
                    {
                      action: t('deleteButton'),
                    },
                  ))
                )
                  return;
                try {
                  await del.mutateAsync({ id: space.id });
                  await refreshWiki(qc);
                  router.replace(routes.wiki());
                } catch (e) {
                  fail(e);
                }
              }}
            >
              {t('deleteButton')}
            </Button>
          </SettingsRow>
        </Panel>
      )}
      <UnsavedBar
        show={dirty}
        pending={update.isPending}
        onSave={save}
        onDiscard={discard}
      />
    </div>
  );
}

function Permissions({ space }: { space: WikiSpaceOut }) {
  const t = useTranslations('wikiSettings');
  const tr = useTranslations('project');
  const qc = useQueryClient();
  const fail = useFail();
  const ctx = useWorkspaceCtx();
  const members = useMembers(ctx.workspace?.project_id);
  const grantsQ = useListWikiSpaceGrants(space.id, {
    query: { enabled: space.can_admin },
  });
  const grants = body(grantsQ.data) ?? [];
  const update = useUpdateWikiSpace();
  const put = usePutWikiSpaceGrant();
  const del = useDeleteWikiSpaceGrant();
  const [pick, setPick] = useState<string | null>(null);
  const [role, setRole] = useState<string | null>('member');
  const [inviting, setInviting] = useState(false);
  const refresh = async () => {
    await refreshWiki(qc);
    await grantsQ.refetch();
  };
  const byId = new Map(members.map((m) => [m.user_id, m]));
  const admins = members.filter(
    (m) => m.role === 'admin' || m.role === 'owner',
  );
  const granted = grants
    .map((g) => ({ g, m: byId.get(g.user_id) }))
    .filter((x) => !!x.m && !admins.some((a) => a.user_id === x.g.user_id));
  const candidates = members.filter(
    (m) =>
      !admins.some((a) => a.user_id === m.user_id) &&
      !grants.some((g) => g.user_id === m.user_id),
  );
  const roleSelect = (
    value: string | null,
    onChange: (v: string | null) => void,
    hideLabel = false,
  ) => (
    <SimpleSelect
      hideLabel={hideLabel}
      label={tr('role')}
      value={value}
      onChange={onChange}
      options={ROLES.map((r) => ({ value: r, label: tr(`roles.${r}`) }))}
    />
  );

  return (
    <div className="flex flex-col gap-6">
      <Panel>
        <Panel.Header>
          <div>
            <Panel.Title>{t('visibility')}</Panel.Title>
            <Panel.Description>{t('visibilityHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        <Panel.Content>
          <RadioGroup
            aria-label={t('visibility')}
            value={space.access_type}
            onChange={async (v) => {
              try {
                await update.mutateAsync({
                  id: space.id,
                  data: { access_type: v },
                });
                await refresh();
                toast.success(t('saved'));
              } catch (e) {
                fail(e);
              }
            }}
            className="gap-3"
            data-testid="wiki-visibility"
          >
            {(['public', 'private'] as const).map((v) => {
              const Icon = v === 'public' ? Globe : Lock;
              return (
                <Radio
                  key={v}
                  value={v}
                  className="rounded-xl border border-separator transition-colors data-[selected=true]:border-accent data-[selected=true]:bg-accent-soft"
                  data-testid={`wiki-visibility-${v}`}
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
        </Panel.Content>
      </Panel>

      {space.can_admin && (
        <Panel testId="wiki-space-people">
          <Panel.Header>
            <div>
              <Panel.Title>{t('people')}</Panel.Title>
              <Panel.Description>{t('peopleHelp')}</Panel.Description>
            </div>
            <Button
              size="sm"
              variant="secondary"
              onPress={() => setInviting(true)}
              data-testid="wiki-invite-guest"
            >
              <UserPlus size={14} />
              {t('inviteGuest')}
            </Button>
          </Panel.Header>
          <InviteDialog
            isOpen={inviting}
            onClose={() => setInviting(false)}
            roles={['viewer', 'member']}
            mailEnabled={false}
            onLink={async ({ role: r, hours, uses }) => {
              const res = await createWikiSpaceInvite(space.id, {
                role: r,
                expires_in_hours: hours,
                max_uses: uses,
              });
              if (res.status !== 200) throw new Error('invite');
              return res.data;
            }}
            onEmail={async () => {}}
          />
          <Stagger as="ul" className="divide-y divide-separator">
            {space.access_type === 'public' && (
              <li className="flex items-center gap-3 px-5 py-3 text-sm">
                <span className="flex size-8 items-center justify-center rounded-full bg-default text-muted">
                  <Globe size={14} />
                </span>
                <div className="min-w-0 flex-1">
                  <p className="font-medium">{t('everyone')}</p>
                  <p className="text-xs text-muted">{t('everyoneHelp')}</p>
                </div>
              </li>
            )}
            {admins.map((m) => (
              <li key={m.user_id} className="flex items-center gap-3 px-5 py-3">
                <UserAvatar user={m} />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{fullName(m)}</p>
                  <p className="truncate text-xs text-muted">{m.email}</p>
                </div>
                <Chip size="sm">
                  <Chip.Label>{t('workspaceAdmin')}</Chip.Label>
                </Chip>
              </li>
            ))}
            {granted.map(({ g, m }) => (
              <li
                key={g.user_id}
                className="flex items-center gap-3 px-5 py-3"
                data-testid="wiki-grant"
              >
                <UserAvatar user={m!} />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{fullName(m!)}</p>
                  <p className="truncate text-xs text-muted">{m!.email}</p>
                </div>
                <div className="w-36">
                  {roleSelect(
                    g.role,
                    async (v) => {
                      if (!v) return;
                      try {
                        await put.mutateAsync({
                          id: space.id,
                          userId: g.user_id,
                          data: { role: v },
                        });
                        await refresh();
                      } catch (e) {
                        fail(e);
                      }
                    },
                    true,
                  )}
                </div>
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={t('remove')}
                  onPress={async () => {
                    try {
                      await del.mutateAsync({
                        id: space.id,
                        userId: g.user_id,
                      });
                      await refresh();
                    } catch (e) {
                      fail(e);
                    }
                  }}
                >
                  <Trash2 size={14} />
                </Button>
              </li>
            ))}
          </Stagger>
          {candidates.length > 0 && (
            <div className="flex flex-wrap items-end gap-2 border-t border-separator px-5 py-4">
              <div className="min-w-48 flex-1">
                <SimpleSelect
                  label={t('addPerson')}
                  value={pick}
                  onChange={setPick}
                  options={candidates.map((m) => ({
                    value: m.user_id,
                    label: fullName(m),
                  }))}
                  testId="wiki-grant-person"
                />
              </div>
              <div className="w-36">{roleSelect(role, setRole)}</div>
              <Button
                isDisabled={!pick}
                data-testid="wiki-grant-add"
                onPress={async () => {
                  if (!pick) return;
                  try {
                    await put.mutateAsync({
                      id: space.id,
                      userId: pick,
                      data: { role: role ?? 'member' },
                    });
                    setPick(null);
                    await refresh();
                    toast.success(t('added'));
                  } catch (e) {
                    fail(e);
                  }
                }}
              >
                {t('add')}
              </Button>
            </div>
          )}
        </Panel>
      )}
    </div>
  );
}

function Templates({ space }: { space: WikiSpaceOut }) {
  const t = useTranslations('wikiSettings');
  const locale = useLocale();
  const fail = useFail();
  const q = useListWikiPageTemplates(space.id);
  const own = body(q.data) ?? [];
  const del = useDeleteWikiPageTemplate();
  return (
    <div className="flex flex-col gap-6">
      <Panel testId="wiki-space-templates">
        <Panel.Header>
          <div>
            <Panel.Title>{t('ownTemplates')}</Panel.Title>
            <Panel.Description>{t('ownTemplatesHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        {own.length === 0 ? (
          <p className="px-5 py-6 text-sm text-muted">{t('noTemplates')}</p>
        ) : (
          <Stagger as="ul" className="divide-y divide-separator">
            {own.map((tpl) => (
              <li
                key={tpl.id}
                className="flex items-center gap-3 px-5 py-3"
                data-testid={`wiki-space-template-${tpl.name}`}
              >
                <span className="flex size-8 items-center justify-center rounded-lg bg-accent-soft text-accent">
                  <LayoutTemplate size={15} />
                </span>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{tpl.name}</p>
                  <p className="truncate text-xs text-muted">
                    {t('templateBy', {
                      name: tpl.created_by_name ?? '—',
                      date: formatDate(tpl.created_at, locale),
                    })}
                  </p>
                </div>
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={t('deleteTemplate')}
                  onPress={async () => {
                    if (
                      !(await confirmAction(
                        t('confirmDeleteTemplate', { name: tpl.name }),
                        {
                          action: t('deleteTemplate'),
                        },
                      ))
                    )
                      return;
                    try {
                      await del.mutateAsync({ id: tpl.id });
                      await q.refetch();
                    } catch (e) {
                      fail(e);
                    }
                  }}
                >
                  <Trash2 size={14} />
                </Button>
              </li>
            ))}
          </Stagger>
        )}
      </Panel>
      <Panel>
        <Panel.Header>
          <div>
            <Panel.Title>{t('builtInTemplates')}</Panel.Title>
            <Panel.Description>{t('builtInTemplatesHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        <ul className="divide-y divide-separator">
          {builtInTemplates(locale).map((tpl) => (
            <li key={tpl.id} className="px-5 py-3">
              <p className="text-sm font-medium">{tpl.name}</p>
              <p className="text-xs text-muted">{tpl.description}</p>
            </li>
          ))}
        </ul>
      </Panel>
    </div>
  );
}
