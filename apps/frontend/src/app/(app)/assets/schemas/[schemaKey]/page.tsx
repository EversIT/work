import { Suspense } from 'react';
import { SchemaPage } from '../../../../../components/assets/schema-page';
import { staticParams } from '../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.assetSchemas;

export default async function Page({
  params,
}: {
  params: Promise<{ schemaKey: string }>;
}) {
  const { schemaKey } = await params;
  return (
    <Suspense>
      <SchemaPage schemaKey={schemaKey.toUpperCase()} />
    </Suspense>
  );
}
