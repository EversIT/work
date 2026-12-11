import { AlertDetailPage } from '../../../../../../../../components/ops/alert-detail';

export default async function Page({
  params,
}: {
  params: Promise<{ number: string }>;
}) {
  const { number } = await params;
  return <AlertDetailPage number={Number(number)} />;
}
