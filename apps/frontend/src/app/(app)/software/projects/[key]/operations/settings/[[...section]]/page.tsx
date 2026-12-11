import { notFound } from 'next/navigation';
import { OpsSettingsShell } from '../../../../../../../../components/ops/ops-settings';

export default async function Page({
  params,
}: {
  params: Promise<{ key: string; section?: string[] }>;
}) {
  const { section } = await params;
  if (section && section.length > 1) notFound();
  return <OpsSettingsShell segment={section?.[0]} />;
}
