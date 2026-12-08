#!/usr/bin/env node
// Builds a container image with `docker buildx build`. It is what the `container` and
// `container:local` targets run (see apps/*/project.json), in CI (publish.yml, the e2e job) and
// from a maintainer's machine (scripts/publish-local.sh).
//
// Options (repeatable ones may be given more than once):
//   --file <path>            Dockerfile, relative to the workspace root
//   --image <name>           image name, e.g. work-backend
//   --image-env <VAR>        take the image name from this environment variable instead
//                            (publish.yml and publish-local.sh set EVERSIT_WORK_*)
//   --tag <tag>              use exactly these tags; without it the tags are computed (below)
//   --platform <list>        e.g. linux/amd64,linux/arm64
//   --build-arg <K=V>        `{revision}` in the value is replaced by the git commit
//   --cache                  read the registry cache <image>:buildcache, and write it on --push
//   --push[=true|false]      push the image (the publish workflow passes `-- --push=true`)
//   --load                   load the image into the local docker engine
//
// Computed tags, the same set the publish workflow has always produced:
//   latest, sha-<7 chars of the commit>, and on a release tag vX.Y.Z also X.Y.Z, X.Y and X
//   (only X.Y.Z for a pre-release such as v1.2.0-rc.1).
import { spawnSync } from 'node:child_process';

function parse(argv) {
  const opts = { tag: [], platform: [], 'build-arg': [] };
  for (let i = 0; i < argv.length; i++) {
    const raw = argv[i];
    if (!raw.startsWith('--')) throw new Error(`unexpected argument: ${raw}`);
    const eq = raw.indexOf('=');
    const key = raw.slice(2, eq === -1 ? undefined : eq);
    let value = eq === -1 ? undefined : raw.slice(eq + 1);
    if (['cache', 'push', 'load'].includes(key)) {
      opts[key] = value === undefined ? true : value === 'true';
      continue;
    }
    if (value === undefined) value = argv[++i];
    if (value === undefined) throw new Error(`--${key} needs a value`);
    if (Array.isArray(opts[key])) opts[key].push(value);
    else if (['file', 'image', 'image-env'].includes(key)) opts[key] = value;
    else throw new Error(`unknown option: --${key}`);
  }
  return opts;
}

function git(...args) {
  const r = spawnSync('git', args, { encoding: 'utf8' });
  return r.status === 0 ? r.stdout.trim() : '';
}

/** The release version when this commit is a release tag (vX.Y.Z), else undefined. */
function releaseVersion() {
  const ref =
    process.env.GITHUB_REF_TYPE === 'tag'
      ? process.env.GITHUB_REF_NAME
      : git('describe', '--tags', '--exact-match', '--match', 'v*');
  const m = /^v(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?$/.exec(ref ?? '');
  return m && { full: ref.slice(1), major: m[1], minor: m[2], pre: !!m[4] };
}

/** The repository URL for the image label, without any credentials in it. */
function sourceUrl() {
  if (process.env.GITHUB_SERVER_URL && process.env.GITHUB_REPOSITORY)
    return `${process.env.GITHUB_SERVER_URL}/${process.env.GITHUB_REPOSITORY}`;
  const remote = git('remote', 'get-url', 'origin');
  try {
    const u = new URL(remote);
    u.username = '';
    u.password = '';
    return u.toString().replace(/\.git$/, '');
  } catch {
    return '';
  }
}

function main() {
  const o = parse(process.argv.slice(2));
  if (!o.file) throw new Error('--file is required');
  const image = o['image-env'] ? process.env[o['image-env']] : o.image;
  if (!image)
    throw new Error(
      o['image-env']
        ? `${o['image-env']} is not set (publish.yml and scripts/publish-local.sh set it)`
        : '--image or --image-env is required',
    );

  const revision = process.env.GITHUB_SHA || git('rev-parse', 'HEAD');
  const version = releaseVersion();
  let tags = o.tag;
  if (tags.length === 0) {
    tags = ['latest'];
    if (revision) tags.push(`sha-${revision.slice(0, 7)}`);
    if (version) {
      tags.push(version.full);
      if (!version.pre)
        tags.push(`${version.major}.${version.minor}`, version.major);
    }
  }

  const labels = {
    'org.opencontainers.image.title': image.split('/').pop(),
    'org.opencontainers.image.revision': revision,
    'org.opencontainers.image.source': sourceUrl(),
    'org.opencontainers.image.created': new Date().toISOString(),
    'org.opencontainers.image.version': version?.full ?? tags[0],
  };

  const args = ['buildx', 'build', '--file', o.file];
  for (const p of o.platform) args.push('--platform', p);
  for (const a of o['build-arg'])
    args.push('--build-arg', a.replaceAll('{revision}', revision || 'unknown'));
  for (const t of tags) args.push('--tag', `${image}:${t}`);
  for (const [k, v] of Object.entries(labels))
    if (v) args.push('--label', `${k}=${v}`);
  if (o.cache) {
    args.push('--cache-from', `type=registry,ref=${image}:buildcache`);
    if (o.push)
      args.push('--cache-to', `type=registry,ref=${image}:buildcache,mode=max`);
  }
  if (o.push) args.push('--push');
  if (o.load) args.push('--load');
  args.push('.');

  console.log(`docker ${args.join(' ')}`);
  const r = spawnSync('docker', args, { stdio: 'inherit' });
  if (r.error) throw r.error;
  process.exit(r.status ?? 1);
}

try {
  main();
} catch (e) {
  console.error(`container-build: ${e.message}`);
  process.exit(1);
}
