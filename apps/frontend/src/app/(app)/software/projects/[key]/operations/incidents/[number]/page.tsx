import { IncidentDetailPage } from '../../../../../../../../components/ops/incident-detail';

export default async function Page({
  params,
}: {
  params: Promise<{ number: string }>;
}) {
  const { number } = await params;
  return <IncidentDetailPage number={Number(number)} />;
}
