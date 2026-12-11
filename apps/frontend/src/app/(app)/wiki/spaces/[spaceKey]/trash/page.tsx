import { WikiTrash } from '../../../../../../components/wiki/wiki-trash';

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string }>;
}) {
  const { spaceKey } = await params;
  return <WikiTrash spaceKey={spaceKey.toUpperCase()} />;
}
