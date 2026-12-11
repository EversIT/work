import { WikiTrash } from '../../../../../../components/wiki/wiki-trash';
import { staticParams } from '../../../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.wikiSpace;

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string }>;
}) {
  const { spaceKey } = await params;
  return <WikiTrash spaceKey={spaceKey.toUpperCase()} />;
}
