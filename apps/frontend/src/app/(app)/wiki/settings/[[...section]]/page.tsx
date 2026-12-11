import { WikiSettings } from '../../../../../components/wiki/wiki-settings';

export default async function Page({
  params,
}: {
  params: Promise<{ section?: string[] }>;
}) {
  const { section } = await params;
  return <WikiSettings segment={section?.[0]} />;
}
