import { WikiSpaceRedirect } from '../../../../../../components/wiki/wiki-home';

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string }>;
}) {
  const { spaceKey } = await params;
  return <WikiSpaceRedirect spaceKey={spaceKey.toUpperCase()} />;
}
