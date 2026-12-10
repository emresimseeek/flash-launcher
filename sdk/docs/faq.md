# FAQ

## Why did my plugin stop after I edited a file?

Flash pins the folder's Blake3 hash at install. After editing files inside an installed plugin or
script folder, install the folder again to approve the new contents.

## Where should a plugin store state or temporary files?

Write only inside `ctx.dataDir` (also the process's working directory). Never write inside the
plugin folder itself.

## Why does `flash check` reject `enum`?

Node.js runs `.ts` files with type stripping and no compilation step. Only erasable TypeScript
syntax is supported (`--erasableSyntaxOnly`). Use string literal unions instead of `enum`.

## Can I share one `typescript` install across several plugins?

Yes. Install `typescript@7.0.2` in a parent folder's `node_modules/`. Both Node and `flash check`
walk parent directories to find it, keeping `node_modules/` out of each plugin's hashed folder.

## Why did my script command not find `brew` or `node`?

GUI apps on macOS inherit a minimal `PATH`. Set `PATH` explicitly at the top of your script when
calling tools outside `/usr/bin:/bin`.
