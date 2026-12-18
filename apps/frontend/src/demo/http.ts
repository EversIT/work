// What the parts of the demo API share: a request as a handler sees it, and the usual answers.

export type Json = Record<string, unknown>;
export type Result = { status: number; data: unknown };
export type Ctx = { p: string[]; q: URLSearchParams; b: Json };
export type On = (method: string, path: string, h: (c: Ctx) => Result) => void;

export const ok = (data: unknown): Result => ({ status: 200, data });
export const done = () => ok({ ok: true });
export const notFound = (): Result => ({
  status: 404,
  data: { error: 'not found' },
});
export const bad = (error: string): Result => ({
  status: 400,
  data: { error },
});

export const now = () => new Date().toISOString();
