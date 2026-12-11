import { redirect } from 'next/navigation';

export default async function Page({
  params,
}: {
  params: Promise<{ spaceKey: string }>;
}) {
  const { spaceKey } = await params;
  redirect(`/wiki/spaces/${spaceKey}/overview`);
}
