import { PageHistory } from '../../../../../../../components/wiki/page-history';
import { staticParams } from '../../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.wikiHistory;

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string; pageId: string }>;
}) {
  const { spaceKey, pageId } = await params;
  return <PageHistory spaceKey={spaceKey.toUpperCase()} pageRef={pageId} />;
}
