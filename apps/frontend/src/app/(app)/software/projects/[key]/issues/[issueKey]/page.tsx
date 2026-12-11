import { IssueRoute } from '../../../../../../../components/shell/route-pages';
import { staticParams } from '../../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.issue;

export default async function Page({
  params,
}: {
  params: Promise<{ key: string; issueKey: string }>;
}) {
  const { issueKey } = await params;
  return <IssueRoute issueKey={issueKey.toUpperCase()} />;
}
