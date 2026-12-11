import { redirect } from 'next/navigation';
import { staticParams } from '../../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.wikiSpace;

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string }>;
}) {
  const { spaceKey } = await params;
  redirect(`/wiki/spaces/${spaceKey}/overview`);
}
