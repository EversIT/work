# Upgrade and backup

## Upgrade

**Which version runs, and is there a newer one?** The account menu shows the version to everyone. Instance
administrators also see it in **Administration → Overview**, next to the frontend's version, and get a notice at
the top of the app when a newer release is out (closed per version). For that the backend asks GitHub for the
newest release twice a day; the request carries nothing about your instance. Set `WORK_UPDATE_CHECK=false` to turn
it off, for example on a server without internet access.

If frontend and backend report different versions, one of the two images was not updated: change both tags.

1. Read the [release notes](https://github.com/EversIT/work/releases) of every version you skip.
2. [Back up](#backup-and-restore) the database.
3. Change both image tags in `.env` to the new version.
4. Apply:

   ```sh
   docker compose pull
   docker compose up -d
   ```

Database migrations run automatically when the backend starts. They only move forward, so a downgrade means
restoring a backup taken before the upgrade.

## Backup and restore

**Administration → Backups** backs up the whole instance: every table of the database, read in one
consistent snapshot, and every stored file, in one archive. Archives go to one or more targets:

- **Server**: a folder in `WORK_BACKUP_DIR` (the `backups` volume with Compose). It is set up from the start.
- **S3-compatible**: AWS S3, MinIO, Wasabi, Hetzner Object Storage, Cloudflare R2, … (bucket, region, endpoint, prefix).
- **Azure Blob Storage**: account, container, prefix.

Switch on the **daily backup** and pick a time; each target keeps its newest backups (14 by default) and
deletes older ones. **Back up now** runs one at once. Every backup can be downloaded, to keep a copy on your
own computer. Access keys of targets are stored encrypted (they need `WORK_ENCRYPTION_KEY`).

Set `WORK_BACKUP_KEY` (`openssl rand -base64 32`) to encrypt the archives (AES-256-GCM). Keep that key
somewhere else than the backups: without it an encrypted backup cannot be restored. Keep `.env` too: without
`WORK_JWT_SECRET` and `WORK_ENCRYPTION_KEY`, stored two-factor secrets and tokens cannot be read after a restore.

**Restore** (from a target or an uploaded file) replaces all data with the backup's, in one transaction: if
anything fails, nothing has changed. Everybody signs in again afterwards. A backup restores into the version
that made it; to go back to an older backup after an upgrade, start that version, restore, then upgrade. The
backup settings and history themselves are not replaced.

When the instance cannot be reached any more, the same works from the command line:

```sh
# a backup into the backups volume (or give a file name)
docker compose exec backend app backup
# restore a backup file (it must be inside the container, e.g. in /data/backups)
docker compose exec backend app restore /data/backups/default/work-backup-20261211-020000.workbackup --yes
```

Test a restore on another machine before you need it.

## Demo

The demo is the normal frontend image started in demo mode. It needs neither a database nor a backend: every API
call is answered in the browser from made-up data, nothing is stored, and a reload starts over.

```sh
docker run -d -p 3000:3000 -e DEMO_MODE=true eversit/work-frontend:latest
```

`DEMO_MODE` is read when the server starts, so the same image serves the real app and the demo. To link the
documentation to it, set the repository variable `DOCS_DEMO_URL` to the demo's address before building the docs.
