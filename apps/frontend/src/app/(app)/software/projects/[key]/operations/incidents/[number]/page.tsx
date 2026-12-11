import { IncidentDetailPage } from '../../../../../../../../components/ops/incident-detail';
import { staticParams } from '../../../../../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.opsNumber;

export default async function Page({
  params,
}: {
  params: Promise<{ number: string }>;
}) {
  const { number } = await params;
  return <IncidentDetailPage number={Number(number)} />;
}
