'use client';

import { useResolveIssue } from '../../api/generated/cards/cards';
import { body } from '../../lib/api';
import { IssueView } from './issue-view';

/**
 * The issue a board or backlog shows over itself, named by its key in the address
 * (`?selectedIssue=ACME-12`, as in Jira). `knownId` skips the lookup when the card is already
 * loaded on the page.
 */
export function SelectedIssue({
  issueKey,
  knownId,
  workspaceId,
  onClose,
}: {
  issueKey: string;
  knownId?: string;
  workspaceId: string;
  onClose: () => void;
}) {
  const found = useResolveIssue(issueKey.toUpperCase(), {
    query: { enabled: !knownId, retry: false },
  });
  const cardId = knownId ?? body(found.data)?.id;
  if (!cardId) return null;
  return (
    <IssueView
      cardId={cardId}
      workspaceId={workspaceId}
      variant="modal"
      onClose={onClose}
    />
  );
}
