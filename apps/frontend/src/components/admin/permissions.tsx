'use client';

import { Button, Label, Radio, RadioGroup, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Globe, ShieldCheck, UserCheck } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  getAdminGetPolicyQueryKey,
  useAdminGetPolicy,
  useAdminUpdatePolicy,
} from '../../api/generated/admin/admin';
import { body, errorKind, serverMessage } from '../../lib/api';
import { Panel } from '../ui/settings';

const MODES = [
  { id: 'admins', icon: ShieldCheck },
  { id: 'granted', icon: UserCheck },
  { id: 'everyone', icon: Globe },
] as const;

/**
 * What the instance lets people do: whether new people may sign up, and who may start workspaces. Administrators always may;
 * with "certain people" the right is handed out in the user list.
 */
export function Permissions() {
  const t = useTranslations('admin.permissions');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const policy = body(useAdminGetPolicy().data);
  const update = useAdminUpdatePolicy();

  const save = async (data: {
    workspace_creation?: string | null;
    registration_enabled?: boolean | null;
  }) => {
    try {
      await update.mutateAsync({ data });
      await qc.invalidateQueries({ queryKey: getAdminGetPolicyQueryKey() });
      // The person's own "may create" flag comes with /me.
      await qc.invalidateQueries();
      toast.success(t('saved'));
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    }
  };

  if (!policy) return null;
  return (
    <div className="flex flex-col gap-6">
      <Panel data-testid="admin-registration">
        <Panel.Header>
          <div>
            <Panel.Title>{t('registration')}</Panel.Title>
            <Panel.Description>{t('registrationHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        <Panel.Content className="flex flex-col gap-3">
          <Switch
            isSelected={policy.registration_enabled}
            onChange={(v) => void save({ registration_enabled: v })}
            data-testid="registration-enabled"
          >
            <Switch.Content>
              <Switch.Control>
                <Switch.Thumb />
              </Switch.Control>
              <Label>{t('registrationOpen')}</Label>
            </Switch.Content>
          </Switch>
          <p className="text-xs text-muted">
            {policy.registration_enabled_set
              ? t('registrationSetHere', {
                  value: String(policy.registration_enabled_default),
                })
              : t('registrationFromConfig')}
            {policy.registration_enabled_set ? (
              <Button
                size="sm"
                variant="ghost"
                className="ml-2 h-6"
                onPress={() => void save({ registration_enabled: null })}
                data-testid="registration-reset"
              >
                {t('reset')}
              </Button>
            ) : null}
          </p>
        </Panel.Content>
      </Panel>
      <Panel data-testid="admin-permissions">
        <Panel.Header>
          <div>
            <Panel.Title>{t('workspaceCreation')}</Panel.Title>
            <Panel.Description>{t('workspaceCreationHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        <Panel.Content className="flex flex-col gap-3">
          <RadioGroup
            aria-label={t('workspaceCreation')}
            value={policy.workspace_creation}
            onChange={(v) => void save({ workspace_creation: v })}
            className="gap-3"
            data-testid="workspace-creation"
          >
            {MODES.map(({ id, icon: Icon }) => (
              <Radio
                key={id}
                value={id}
                className="rounded-xl border border-separator transition-colors data-[selected=true]:border-accent data-[selected=true]:bg-accent-soft"
                data-testid={`workspace-creation-${id}`}
              >
                <Radio.Content className="w-full items-start p-3">
                  <Radio.Control>
                    <Radio.Indicator />
                  </Radio.Control>
                  <span className="flex flex-col gap-1">
                    <Label className="flex items-center gap-2 self-start">
                      <Icon size={14} />
                      {t(`mode.${id}.title`)}
                    </Label>
                    <span className="text-xs text-muted">
                      {t(`mode.${id}.help`)}
                    </span>
                  </span>
                </Radio.Content>
              </Radio>
            ))}
          </RadioGroup>
          <p className="text-xs text-muted">
            {policy.workspace_creation_set
              ? t('setHere', {
                  mode: t(`mode.${policy.workspace_creation_default}.title`),
                })
              : t('fromConfig')}
            {policy.workspace_creation_set ? (
              <Button
                size="sm"
                variant="ghost"
                className="ml-2 h-6"
                onPress={() => void save({ workspace_creation: null })}
                data-testid="workspace-creation-reset"
              >
                {t('reset')}
              </Button>
            ) : null}
          </p>
        </Panel.Content>
      </Panel>
    </div>
  );
}
