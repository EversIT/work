import { OnCallPage } from '../../../../../../../components/ops/on-call-page';
import { staticParams } from '../../../../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.workspace;

export default function Page() {
  return <OnCallPage />;
}
