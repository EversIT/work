import { AlertDetailPage } from '../../../../../../../../components/ops/alert-detail';
import { staticParams } from '../../../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.opsNumber;

export default async function Page({
  params,
}: {
  params: Promise<{ number: string }>;
}) {
  const { number } = await params;
  return <AlertDetailPage number={Number(number)} />;
}
