import { ObjectPage } from '../../../../../components/assets/object-page';
import { staticParams } from '../../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.assetObjects;

export default async function Page({
  params,
}: {
  params: Promise<{ objectKey: string }>;
}) {
  const { objectKey } = await params;
  return <ObjectPage objectKey={objectKey.toUpperCase()} />;
}
