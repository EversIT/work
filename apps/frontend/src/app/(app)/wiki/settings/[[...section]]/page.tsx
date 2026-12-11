import { WikiSettings } from '../../../../../components/wiki/wiki-settings';
import { staticParams } from '../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.wikiSettings;

export default async function Page({
  params,
}: {
  params: Promise<{ section?: string[] }>;
}) {
  const { section } = await params;
  return <WikiSettings segment={section?.[0]} />;
}
