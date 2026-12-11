import { Suspense } from 'react';
import { SchemaPage } from '../../../../../components/assets/schema-page';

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
