import { ObjectPage } from '../../../../../components/assets/object-page';
import { staticParams } from '../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.assetObjects;

export default async function Page({
  params,
}: {
  params: Promise<{ objectKey: string }>;
}) {
  const { objectKey } = await params;
  return <ObjectPage objectKey={objectKey.toUpperCase()} />;
}
