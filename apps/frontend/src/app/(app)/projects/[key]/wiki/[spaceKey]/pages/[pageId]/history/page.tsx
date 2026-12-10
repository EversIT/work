import { PageHistory } from '../../../../../../../../../components/wiki/page-history';

export default async function Page({
  params,
}: {
  params: Promise<{ key: string; spaceKey: string; pageId: string }>;
}) {
  const { spaceKey, pageId } = await params;
  return <PageHistory spaceKey={spaceKey.toUpperCase()} pageId={pageId} />;
}
