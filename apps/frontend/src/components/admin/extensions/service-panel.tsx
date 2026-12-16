'use client';

import { Button, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Plus, X } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { useAdminListProjects } from '../../../api/generated/admin/admin';
import {
  allowAppServiceProject,
  getGetAppServiceQueryKey,
  removeAppServiceProject,
  useGetAppService,
} from '../../../api/generated/extensions/extensions';
import type { AppOut } from '../../../api/generated/model';
import { body, errorKind } from '../../../lib/api';
import { SimpleSelect } from '../../ui/inputs';

const ROLES = ['viewer', 'member', 'admin'] as const;

/**
 * The account an app acts with where no person is present: the projects it may work in, and as what. Only for
 * an app that was granted the scope when it was installed; until a project is added it can reach nothing.
 */
export function ServicePanel({ app }: { app: AppOut }) {
  const t = useTranslations('extensions.service');
  const qc = useQueryClient();
  const allowed = app.scopes.some((s) => s.scope === 'identity:service');
  const service = body(
    useGetAppService(app.id, { query: { enabled: allowed } }).data,
  );
  const projects = body(
    useAdminListProjects({ query: { enabled: allowed } }).data,
  );
  const [project, setProject] = useState<string | null>(null);
  const [role, setRole] = useState<string | null>('member');
  if (!allowed || !service) return null;

  const refresh = () =>
    qc.invalidateQueries({ queryKey: getGetAppServiceQueryKey(app.id) });
  const fail = (e: unknown) =>
    toast.danger(errorKind(e) === 'forbidden' ? '403' : String(e));
  const taken = new Set(service.projects.map((p) => p.project_id));
  const options = (projects ?? [])
    .filter((p) => !taken.has(p.id))
    .map((p) => ({ value: p.id, label: p.name }));

  return (
    <div
      className="flex flex-col gap-3 border-t border-separator pt-3"
      data-testid="app-service"
    >
      <p className="text-sm font-medium text-foreground">{t('title')}</p>
      <p className="text-xs text-muted">{t('help')}</p>
      {service.projects.length === 0 ? (
        <p className="text-xs text-muted">{t('none')}</p>
      ) : (
        <ul className="flex flex-col gap-1">
          {service.projects.map((p) => (
            <li
              key={p.project_id}
              className="flex items-center justify-between gap-2 text-sm"
              data-testid={`service-project-${p.project_id}`}
            >
              <span>
                {p.name} ·{' '}
                <span className="text-muted">
                  {t(`roles.${p.role as (typeof ROLES)[number]}`)}
                </span>
              </span>
              <Button
                size="sm"
                variant="tertiary"
                aria-label={t('remove')}
                onPress={() =>
                  void removeAppServiceProject(app.id, p.project_id)
                    .then(() => {
                      toast.success(t('removed'));
                      return refresh();
                    })
                    .catch(fail)
                }
              >
                <X size={14} />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap items-end gap-2">
        <div className="min-w-48 flex-1">
          <SimpleSelect
            label={t('project')}
            value={project}
            onChange={setProject}
            options={options}
            testId="service-project"
          />
        </div>
        <div className="min-w-40">
          <SimpleSelect
            label={t('role')}
            value={role}
            onChange={setRole}
            options={ROLES.map((r) => ({ value: r, label: t(`roles.${r}`) }))}
            testId="service-role"
          />
        </div>
        <Button
          size="sm"
          variant="secondary"
          isDisabled={!project || !role}
          onPress={() =>
            project &&
            role &&
            void allowAppServiceProject(app.id, project, { role })
              .then(() => {
                toast.success(t('added'));
                setProject(null);
                return refresh();
              })
              .catch(fail)
          }
          data-testid="service-add"
        >
          <Plus size={14} />
          {t('add')}
        </Button>
      </div>
    </div>
  );
}
