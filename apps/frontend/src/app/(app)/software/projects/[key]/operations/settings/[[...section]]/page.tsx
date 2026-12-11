import { notFound } from 'next/navigation';
import { OpsSettingsShell } from '../../../../../../../../components/ops/ops-settings';
import { staticParams } from '../../../../../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.opsSettings;

export default async function Page({
  params,
}: {
  params: Promise<{ key: string; section?: string[] }>;
}) {
  const { section } = await params;
  if (section && section.length > 1) notFound();
  return <OpsSettingsShell segment={section?.[0]} />;
}
