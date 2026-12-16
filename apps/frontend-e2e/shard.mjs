// Prints the spec files one shard of the browser tests runs, as Playwright file filters, one per line:
//
//   node apps/frontend-e2e/shard.mjs <shard, 1-based> <shards>
//
// Every shard runs on a stack of its own, and admin.spec.ts must run first on a fresh stack (the first
// account of an instance is its administrator, and the AI features the later files use are switched on by
// it), so it is in every shard. The other files are dealt out by size, the biggest first, each to the shard
// that has the least so far: the same answer every time, with no list to keep up to date.
import { readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const FIRST = 'admin.spec.ts';
const dir = fileURLToPath(new URL('./src/', import.meta.url));

export function deal(files, size, shards) {
  const bins = Array.from({ length: shards }, () => ({ total: 0, files: [] }));
  const order = [...files].sort(
    (a, b) => size(b) - size(a) || a.localeCompare(b),
  );
  for (const f of order) {
    const bin = bins.reduce((least, b) => (b.total < least.total ? b : least));
    bin.total += size(f);
    bin.files.push(f);
  }
  return bins.map((b) => b.files.sort());
}

// Playwright takes a filter as a regular expression on the path: anchored, so one name never matches another.
const filter = (f) => `/${f.replace(/\./g, '\\.')}$`;

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const shard = Number(process.argv[2]);
  const shards = Number(process.argv[3]);
  if (
    !Number.isInteger(shard) ||
    !Number.isInteger(shards) ||
    shard < 1 ||
    shard > shards
  ) {
    console.error('usage: node shard.mjs <shard> <shards>');
    process.exit(2);
  }
  const files = readdirSync(dir).filter(
    (f) => f.endsWith('.spec.ts') && f !== FIRST,
  );
  const lines = (f) => readFileSync(dir + f, 'utf8').split('\n').length;
  const mine = deal(files, lines, shards)[shard - 1];
  for (const f of [FIRST, ...mine]) console.log(filter(f));
}
