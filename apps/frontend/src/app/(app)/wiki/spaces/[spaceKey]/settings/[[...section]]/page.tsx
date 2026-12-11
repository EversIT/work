import { WikiSpaceSettings } from '../../../../../../../components/wiki/space-settings';
import { staticParams } from '../../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.wikiSpaceSettings;

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string; section?: string[] }>;
}) {
  const { spaceKey, section } = await params;
  return (
    <WikiSpaceSettings
      spaceKey={spaceKey.toUpperCase()}
      segment={section?.[0]}
    />
  );
}
