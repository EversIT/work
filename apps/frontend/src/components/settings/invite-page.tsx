'use client';

import { routes } from '../../lib/routes';
import { Alert, Button, Card } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useTranslations } from 'next-intl';
import { useRouter, useSearchParams } from 'next/navigation';
import { useState } from 'react';
import { acceptInvite } from '../../api/generated/projects/projects';
import {
  getWorkspace,
  listWorkspaces,
} from '../../api/generated/workspaces/workspaces';
import { body, errorKind } from '../../lib/api';
import { rememberWorkspace } from '../../lib/current-workspace';

export function InvitePage() {
  const t = useTranslations('project');
  const params = useSearchParams();
  const router = useRouter();
  const qc = useQueryClient();
  const token = params.get('token');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  return (
    <div className="mx-auto max-w-md p-4 pt-16">
      <Card>
        <Card.Header>
          <Card.Title>{t('joinTitle')}</Card.Title>
          <Card.Description>{t('joinText')}</Card.Description>
        </Card.Header>
        <Card.Content className="flex flex-col gap-3">
          {(!token || error) && (
            <Alert status="danger">
              <Alert.Content>
                <Alert.Description>
                  {error ?? t('inviteInvalid')}
                </Alert.Description>
              </Alert.Content>
            </Alert>
          )}
          <Button
            isDisabled={!token}
            isPending={pending}
            data-testid="accept-invite"
            onPress={async () => {
              setPending(true);
              setError(null);
              try {
                const res = await acceptInvite({ token: token ?? '' });
                await qc.invalidateQueries();
                // An invitation to one project opens that project, not the workspace.
                let to = routes.home();
                // A guest of one wiki space lands in that space.
                if (res.status === 200 && res.data.space_key) {
                  if (res.data.workspace_id)
                    rememberWorkspace(res.data.workspace_id);
                  router.replace(routes.wikiSpace(res.data.space_key));
                  return;
                }
                if (
                  res.status === 200 &&
                  res.data.workspace_id &&
                  res.data.list_slug
                ) {
                  const ws = body(await getWorkspace(res.data.workspace_id));
                  if (ws)
                    to = routes.project(ws.key_prefix, res.data.list_slug);
                } else if (res.status === 200) {
                  // An invitation to the whole team opens its (first) workspace.
                  const first = body(
                    await listWorkspaces(res.data.project_id),
                  )?.[0];
                  if (first) to = routes.workspace(first.key_prefix);
                }
                router.replace(to);
              } catch (e) {
                setError(
                  errorKind(e) === 'notFound'
                    ? t('inviteInvalid')
                    : t('inviteFailed'),
                );
              } finally {
                setPending(false);
              }
            }}
          >
            {t('acceptInvite')}
          </Button>
        </Card.Content>
      </Card>
    </div>
  );
}
