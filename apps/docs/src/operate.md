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

## Encryption at rest

**Files.** With `WORK_ENCRYPTION_KEY` set, every uploaded file (attachments, images, avatars, wiki files) is
encrypted (AES-256-GCM) before it is written, whether to the `uploads` volume, S3 or Azure. The disk or bucket
only holds ciphertext, and each file is bound to its name so stored files cannot be swapped. Files stored before
the key was set stay readable; encrypt them once:

```sh
docker compose exec backend app encrypt-files
```

It can run while work runs and again at any time. **Administration → System** shows whether files are
encrypted. Keep the key safe and do not change it: without it the files cannot be read, and changing keys is not
supported yet.

**Backups** hold the files decrypted, together with the database: set `WORK_BACKUP_KEY` as well (see above).

**Database and volumes.** PostgreSQL does not encrypt its tables itself, so encrypt the disk the Docker volumes
live on (`db-data`, `uploads`, `backups`, by default under `/var/lib/docker/volumes`):

- At a cloud provider, use its encrypted volumes or disks (most switch them on by default).
- On your own server, put Docker's data on a LUKS-encrypted disk. For a new, empty data disk `/dev/sdb`:

  ```sh
  cryptsetup luksFormat /dev/sdb            # asks for the passphrase: keep it safe
  cryptsetup open /dev/sdb data
  mkfs.ext4 /dev/mapper/data
  systemctl stop docker
  mount /dev/mapper/data /mnt && rsync -a /var/lib/docker/ /mnt/ && umount /mnt
  mount /dev/mapper/data /var/lib/docker    # plus /etc/crypttab and /etc/fstab to open it at boot
  systemctl start docker
  ```

  Unlocking at boot needs the passphrase (or a key file, a TPM or a network unlock such as Tang/Clevis). Plan
  for it before the next reboot.

**On the way.** Browsers reach work over HTTPS through your [reverse proxy](/install#https-and-reverse-proxy).
With Compose the backend talks to PostgreSQL on an internal network only; for a database on another machine add
`?sslmode=verify-full` to `WORK_DATABASE_URL`.

## Demo

The demo is the normal frontend image started in demo mode. It needs neither a database nor a backend: every API
call is answered in the browser from made-up data, nothing is stored, and a reload starts over.

```sh
docker run -d -p 3000:3000 -e DEMO_MODE=true eversit/work-frontend:latest
```

`DEMO_MODE` is read when the server starts, so the same image serves the real app and the demo. To link the
documentation to it, set the repository variable `DOCS_DEMO_URL` to the demo's address before building the docs.
