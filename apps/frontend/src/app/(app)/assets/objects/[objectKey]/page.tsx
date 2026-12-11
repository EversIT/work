import { ObjectPage } from '../../../../../components/assets/object-page';

export default async function Page({
  params,
}: {
  params: Promise<{ objectKey: string }>;
}) {
  const { objectKey } = await params;
  return <ObjectPage objectKey={objectKey.toUpperCase()} />;
}
