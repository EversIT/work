import { Suspense } from 'react';
import { WikiPage } from '../../../../../../../../components/wiki/wiki-page';
import { staticParams } from '../../../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.wikiPage;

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
