# Security

## What local plugins and scripts can do

A local plugin or script command runs as a child process with your user account's permissions.
Install only folders you wrote or reviewed.

## Hash pinning and approval

When you install a local plugin or script folder, Flash walks the folder, refuses links that leave
the folder or dangle, enforces the 20 000-file and 256 MiB caps, and pins the folder's Blake3
hash in `config.toml`.

Before every spawn or script run, Flash re-checks the folder against that pin. If any file changed,
the plugin or script stops until you explicitly install the folder again.

## Privacy in logs

Flash's own log never records plugin ids, folder paths, script names, keywords, query text,
arguments, or output. It records only counts, outcome kinds, durations, and numeric indices.
