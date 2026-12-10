import { WikiTrash } from '../../../../../../../components/wiki/wiki-trash';

export default async function Page({
  params,
}: {
  params: Promise<{ key: string; spaceKey: string }>;
}) {
  const { spaceKey } = await params;
  return <WikiTrash spaceKey={spaceKey.toUpperCase()} />;
}
