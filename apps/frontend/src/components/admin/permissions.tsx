'use client';

import { Button, Label, Radio, RadioGroup, toast } from '@heroui/react';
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
 * What the instance lets people do: for now, who may start workspaces. Administrators always may;
 * with "certain people" the right is handed out in the user list.
 */
export function Permissions() {
  const t = useTranslations('admin.permissions');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const policy = body(useAdminGetPolicy().data);
  const update = useAdminUpdatePolicy();

  const save = async (mode: string | null) => {
    try {
      await update.mutateAsync({ data: { workspace_creation: mode } });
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
          onChange={(v) => void save(v)}
          className="gap-3"
          data-testid="workspace-creation"
        >
          {MODES.map(({ id, icon: Icon }) => (
            <Radio
              key={id}
              value={id}
              className="flex-row items-start gap-3 rounded-xl border border-separator p-3 transition-colors data-[selected=true]:border-accent data-[selected=true]:bg-accent-soft"
              data-testid={`workspace-creation-${id}`}
            >
              <Radio.Control>
                <Radio.Indicator />
              </Radio.Control>
              <Radio.Content className="flex flex-col">
                <Label className="flex items-center gap-2 self-start">
                  <Icon size={14} />
                  {t(`mode.${id}.title`)}
                </Label>
                <p className="text-xs text-muted">{t(`mode.${id}.help`)}</p>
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
              onPress={() => void save(null)}
              data-testid="workspace-creation-reset"
            >
              {t('reset')}
            </Button>
          ) : null}
        </p>
      </Panel.Content>
    </Panel>
  );
}
