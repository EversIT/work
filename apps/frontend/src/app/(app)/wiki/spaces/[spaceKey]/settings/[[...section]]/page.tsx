import { WikiSpaceSettings } from '../../../../../../../components/wiki/space-settings';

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
