import { Suspense } from 'react';
import { IssueSearch } from '../../../../../../components/query/issue-search';
import { staticParams } from '../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.workspace;

/** Issue search with the query language: `/software/projects/ACME/issues?jql=...`. */
export default function Page() {
  return (
    <Suspense>
      <IssueSearch />
    </Suspense>
  );
}
