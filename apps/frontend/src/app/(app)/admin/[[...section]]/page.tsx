import { Suspense } from 'react';
import { AdminPage } from '../../../../components/admin/admin-page';
import { staticParams } from '../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.admin;

export default async function Page({
  params,
}: {
  params: Promise<{ section?: string[] }>;
}) {
  const { section } = await params;
  return (
    <Suspense>
      <AdminPage segment={section?.[0]} />
    </Suspense>
  );
}
