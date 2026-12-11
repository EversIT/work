'use client';

import { routes } from '../../lib/routes';
import { Button, Card, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useTranslations } from 'next-intl';
import { useRouter, useSearchParams } from 'next/navigation';
import { useState } from 'react';
import { HomePage } from '../home/home-page';
import { useCreateProject } from '../../api/generated/projects/projects';
import { useCreateWorkspace } from '../../api/generated/workspaces/workspaces';
import { errorKind, serverMessage } from '../../lib/api';
import { useAllWorkspaces, useCurrentUser } from '../../lib/hooks';
import { TextInput } from '../ui/inputs';

/** Home: everything you are part of; before there is anything, the way to the first workspace. */
export function Home() {
  const t = useTranslations('home');
  const te = useTranslations('errors');
  const router = useRouter();
  const qc = useQueryClient();
  const { workspaces, projects, loading } = useAllWorkspaces();
  const createWorkspace = useCreateWorkspace();
  const createProject = useCreateProject();
  const [error, setError] = useState<string | null>(null);
  const search = useSearchParams();
  const me = useCurrentUser();

  if (loading || !me) {
    return (
      <div className="flex min-h-[60vh] items-center justify-center">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  }
  // `?create=workspace` (from the workspace switcher) asks for one more.
  const allowed = !!me?.can_create_workspaces;
  const adding = allowed && search.get('create') === 'workspace';
  if (workspaces.length > 0 && !adding)
    return <HomePage workspaces={workspaces} />;
  if (!allowed && me) {
    // Only administrators start workspaces: everyone else is invited into one.
    return (
      <div className="mx-auto flex max-w-md flex-col gap-4 px-4 py-16">
        <Card data-testid="no-workspace">
          <Card.Header>
            <Card.Title>{t('welcome')}</Card.Title>
            <Card.Description>{t('waitForInvite')}</Card.Description>
          </Card.Header>
        </Card>
      </div>
    );
  }

  return (
    <div className="mx-auto flex max-w-md flex-col gap-4 px-4 py-16">
      <Card>
        <Card.Header>
          <Card.Title>{adding ? t('newWorkspace') : t('welcome')}</Card.Title>
          <Card.Description>
            {adding ? t('newWorkspaceHelp') : t('createFirst')}
          </Card.Description>
        </Card.Header>
        <Card.Content>
          <form
            className="flex flex-col gap-4"
            onSubmit={async (e) => {
              e.preventDefault();
              setError(null);
              const name = String(new FormData(e.currentTarget).get('name'));
              try {
                const projectId =
                  // Into an organisation you run; a guest elsewhere gets one of their own.
                  projects.find(
                    (p) =>
                      !p.restricted &&
                      (p.role === 'owner' || p.role === 'admin'),
                  )?.id ??
                  (await createProject
                    .mutateAsync({ data: { name: 'My team' } })
                    .then((r) => (r.status === 200 ? r.data.id : undefined)));
                if (!projectId) return;
                const ws = await createWorkspace.mutateAsync({
                  id: projectId,
                  data: { name },
                });
                await qc.invalidateQueries();
                if (ws.status === 200)
                  router.replace(routes.workspace(ws.data.key_prefix));
              } catch (err) {
                setError(serverMessage(err) ?? te(errorKind(err)));
              }
            }}
          >
            <TextInput
              label={t('workspaceName')}
              name="name"
              required
              maxLength={100}
            />
            {error && <p className="text-sm text-danger">{error}</p>}
            <Button type="submit" isPending={createWorkspace.isPending}>
              {t('createWorkspace')}
            </Button>
          </form>
        </Card.Content>
      </Card>
    </div>
  );
}
