import { Suspense } from 'react';
import { WikiPage } from '../../../../../../../../components/wiki/wiki-page';

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string; pageId: string; title?: string[] }>;
}) {
  const { spaceKey, pageId } = await params;
  return (
    <Suspense>
      <WikiPage
        key={pageId}
        spaceKey={spaceKey.toUpperCase()}
        pageId={pageId}
      />
    </Suspense>
  );
}
