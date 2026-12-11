import { Suspense } from 'react';
import { IssueSearch } from '../../../../../../components/query/issue-search';

/** Issue search with the query language: `/software/projects/ACME/issues?jql=...`. */
export default function Page() {
  return (
    <Suspense>
      <IssueSearch />
    </Suspense>
  );
}
