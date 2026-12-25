# work is now called Saman

Saman continues work at <https://github.com/usesaman>. Work 0.5.0 is the last release under the old name.

## Move your installation

A script moves an installation to Saman, once. It becomes available with **Saman 0.6.0**, the first
release under the new name. Until then there is nothing to do: work keeps running as it is.

Once 0.6.0 is out, the script and its guide are at
<https://github.com/usesaman/backend/tree/main/migrate>.

The script keeps your data: it copies the database, renames the `WORK_*` settings to `SAMAN_*` without
changing their values, and leaves the old configuration in place so you can go back.
