import { redirect } from 'next/navigation';

/** Operations open on the alerts. */
export default async function Page({
  params,
}: {
  params: Promise<{ key: string }>;
}) {
  const { key } = await params;
  redirect(`/software/projects/${key}/operations/alerts`);
}
