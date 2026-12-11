import { Suspense } from 'react';
import { BacklogRoute } from '../../../../../../../../components/shell/route-pages';
import { staticParams } from '../../../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.board;

export default async function Page({
  params,
}: {
  params: Promise<{ key: string; slug: string }>;
}) {
  const { slug } = await params;
  return (
    <Suspense>
      <BacklogRoute slug={slug} />
    </Suspense>
  );
}
