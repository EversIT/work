#!/usr/bin/env node
// Packs a release bundle that runs without Docker: the backend binary and the Next.js standalone
// frontend, laid out exactly like the container images (see packages/docker/*.Dockerfile).
//
//   npx nx run-many -t build -p backend frontend
//   node packages/deploy/native/build-bundle.mjs 0.4.1
//
// Result: dist/bundles/work-<version>-<os>-<arch>.tar.gz and a matching .sha256 file. The bundle is
// platform specific (the backend is native code, and the frontend's image library, sharp, ships native
// code), so build it on the platform it is for. CI does this for every release (bundles.yml).
import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
  chmodSync,
} from 'node:fs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { join, resolve } from 'node:path';
import { arch, platform } from 'node:os';

const version = (process.argv[2] ?? 'dev').replace(/^v/, '');
const root = resolve(import.meta.dirname, '../../..');
const os = { win32: 'windows', darwin: 'macos', linux: 'linux' }[platform()];
const cpu = { x64: 'x64', arm64: 'arm64' }[arch()];
if (!os || !cpu)
  throw new Error(`unsupported platform ${platform()}/${arch()}`);

const exe = os === 'windows' ? '.exe' : '';
const backend = join(root, 'dist/target/release', `work-backend${exe}`);
const standalone = join(root, 'dist/apps/frontend/standalone');
const statics = join(root, 'dist/apps/frontend/static');
for (const p of [backend, standalone, statics]) {
  if (!existsSync(p))
    throw new Error(
      `${p} is missing: run \`npx nx run-many -t build -p backend frontend\` first`,
    );
}

const name = `work-${version}-${os}-${cpu}`;
const out = join(root, 'dist/bundles');
const stage = join(out, name);
rmSync(stage, { recursive: true, force: true });
mkdirSync(join(stage, 'bin'), { recursive: true });

cpSync(backend, join(stage, 'bin', `work-backend${exe}`));
if (os !== 'windows') chmodSync(join(stage, 'bin/work-backend'), 0o755);
// Same layout as the frontend image: standalone at the top, static files and public folder beside the app.
cpSync(standalone, join(stage, 'frontend'), { recursive: true });
cpSync(statics, join(stage, 'frontend/dist/apps/frontend/static'), {
  recursive: true,
});
cpSync(
  join(root, 'apps/frontend/public'),
  join(stage, 'frontend/apps/frontend/public'),
  { recursive: true },
);
cpSync(join(root, 'packages/deploy/.env.example'), join(stage, 'env.example'));
writeFileSync(join(stage, 'VERSION'), `${version}\n`);

const archive = join(out, `${name}.tar.gz`);
// Relative paths and cwd: GNU tar (Git Bash on Windows) would read `F:` of a drive path as a remote host.
// bsdtar (Windows 10+, macOS) and GNU tar both understand the rest.
execFileSync('tar', ['-czf', `${name}.tar.gz`, name], {
  cwd: out,
  stdio: 'inherit',
});
rmSync(stage, { recursive: true, force: true });

const sum = createHash('sha256').update(readFileSync(archive)).digest('hex');
writeFileSync(`${archive}.sha256`, `${sum}  ${name}.tar.gz\n`);
console.log(`${archive}\nsha256 ${sum}`);
