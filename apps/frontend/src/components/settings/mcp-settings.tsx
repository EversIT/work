'use client';

import { Button, toast } from '@heroui/react';
import { Copy } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useSyncExternalStore } from 'react';
import { ReadonlyField } from '../ui/inputs';
import { Panel } from '../ui/settings';

/** What the server offers, by area; the names are what an agent calls. */
const AREAS = {
  issues:
    'list_projects, list_lists, issue_fields, search_issues, query_issues, get_issue, find_related_issues, create_issue, update_issue, transition_issue, add_comment, link_issues',
  wiki: 'list_wiki_spaces, list_wiki_pages, search_wiki, get_wiki_page, list_wiki_comments, create_wiki_page, update_wiki_page, add_wiki_comment, set_wiki_labels',
  assets:
    'search_assets, get_asset, list_asset_types, create_asset, update_asset',
  operations:
    'list_alerts, get_alert, create_alert, acknowledge_alert, close_alert, add_alert_note, list_incidents, get_incident, create_incident, update_incident, post_incident_update, who_is_on_call',
  planning:
    'list_sprints, move_to_sprint, list_my_tasks, add_task, set_task_done, list_attachments, list_notifications',
} as const;

const subscribe = () => () => {};

/**
 * The MCP server: how an AI agent (Claude Code, Cursor, any MCP client) works with this
 * instance. It uses a personal API token, so the agent can do what the token's owner can do,
 * and a read-only token cannot change anything. The server needs no language model and is on
 * whether or not the AI features are.
 */
export function McpSettings() {
  const t = useTranslations('mcp');
  const origin = useSyncExternalStore(
    subscribe,
    () => window.location.origin,
    () => '',
  );
  const url = `${origin}/api/v1/mcp`;
  // `<token>` is a placeholder: the person pastes their own token, created above.
  const command = `claude mcp add --transport http work ${url} --header "Authorization: Bearer <token>"`;
  const config = JSON.stringify(
    {
      mcpServers: {
        work: {
          type: 'http',
          url,
          headers: { Authorization: 'Bearer <token>' },
        },
      },
    },
    null,
    2,
  );
  const copy = (text: string) =>
    navigator.clipboard?.writeText(text).then(() => toast.success(t('copied')));

  return (
    <Panel data-testid="mcp-settings">
      <Panel.Header>
        <Panel.Title>{t('title')}</Panel.Title>
        <Panel.Description>{t('description')}</Panel.Description>
      </Panel.Header>
      <Panel.Content className="flex flex-col gap-4">
        <div>
          <p className="mb-1 text-sm font-medium">{t('endpoint')}</p>
          <div className="flex items-center gap-2">
            <ReadonlyField label={t('endpoint')} value={url} testId="mcp-url" />
            <Button
              isIconOnly
              variant="tertiary"
              aria-label={t('copy')}
              onPress={() => copy(url)}
            >
              <Copy size={14} />
            </Button>
          </div>
          <p className="mt-1 text-xs text-muted">{t('endpointHelp')}</p>
        </div>
        <div>
          <p className="mb-1 text-sm font-medium">{t('connect')}</p>
          <pre
            className="overflow-x-auto whitespace-pre-wrap break-all rounded-md bg-default p-3 text-xs"
            data-testid="mcp-command"
          >
            {command}
          </pre>
          <p className="mt-2 mb-1 text-xs text-muted">{t('otherClients')}</p>
          <pre className="overflow-x-auto rounded-md bg-default p-3 text-xs">
            {config}
          </pre>
          <Button
            size="sm"
            variant="tertiary"
            className="mt-1"
            onPress={() => copy(config)}
          >
            <Copy size={14} />
            {t('copy')}
          </Button>
        </div>
        <div>
          <p className="mb-1 text-sm font-medium">{t('tools')}</p>
          <ul
            className="divide-y divide-separator text-sm"
            data-testid="mcp-tools"
          >
            {(Object.keys(AREAS) as (keyof typeof AREAS)[]).map((area) => (
              <li key={area} className="flex flex-col gap-1 py-2">
                <span className="font-medium">{t(`area.${area}`)}</span>
                <code className="text-xs text-muted">{AREAS[area]}</code>
              </li>
            ))}
          </ul>
          <p className="mt-2 text-xs text-muted">{t('safety')}</p>
        </div>
      </Panel.Content>
    </Panel>
  );
}
