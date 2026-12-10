# Check rules (`flash check`)

`flash check [folder]` checks a plugin or script folder before you install it. It prints one
`path:line:col: severity rule: message` line per finding, sorted by path, line, column, and rule,
ending with a summary line (`ok: ...` or `failed: ...`).

Errors block install and make `flash check` exit `1`. Warnings are reported without blocking
install.

## Rules

<!-- flash:table rules check -->
| Rule | Severity | Where | When |
|---|---|---|---|
| `folder/empty` | error | install, check | neither plugin.json nor a script command is found |
| `folder/link-outside` | error | install, check | a link resolves outside the folder |
| `folder/link-dangling` | error | install, check | a link resolves nowhere |
| `folder/too-large` | error | install, check | over 20 000 files or 256 MiB |
| `manifest/size` | error | install, check | plugin.json over 64 KiB |
| `manifest/json` | error | install, check | plugin.json is not valid JSON |
| `manifest/field` | error | install, check | a manifest field breaks a rule, has the wrong type, or a required field is missing |
| `manifest/api` | error | install, check | api is newer than this Flash |
| `manifest/path` | error | install, check | icon, main, or this OS's exec is missing or resolves outside the folder |
| `manifest/unknown-field` | warning | check | a top-level manifest field Flash ignores |
| `script/header` | error | install, check | a script header key is missing, duplicated, or has a bad value |
| `script/argument-without-keyword` | error | install, check | @flash.argument without @flash.keyword |
| `script/name` | error | install, check | a script file name outside [A-Za-z0-9._-]{1,128} or starting with . |
| `script/too-many` | error | install, check | more than 64 script commands in one folder |
| `script/not-executable` | error | install, check | unix: a #! script without an execute bit |
| `script/keyword-duplicate` | error | install, check | a second script command in the folder with a keyword already used |
| `script/other-os` | warning | check | a script command this OS cannot run |
| `script/unknown-key` | warning | check | an @flash. key Flash ignores |
| `sdk/stale` | warning | check | node plugins only: a file in flash/ differs from this Flash's SDK copy |
| `sdk/imports` | warning | check | node plugins only: package.json lacks "#flash" or "#flash/*" |
| `ts/missing` | error | check | a .ts or .mts main and no typescript package found |
| `ts/version` | error | check | a .ts or .mts main and typescript is older than 5.8 |
| `ts/node` | error | check | a .ts or .mts main and no Node.js 24.12 or newer |
| `ts/TS<code>` | error | check | a TypeScript compiler diagnostic |
| `box/entry` | error | install, check | runtime, main or exec in a box package |
| `box/wasm` | error | install, check | plugin.wasm missing, not a regular file, a link, over 16 MiB, or not a WebAssembly component |
| `box/host` | error | install, check | a permissions.network entry breaks the box host syntax |
| `box/files` | error | install, check | permissions.files is not empty |
| `build/jco-missing` | error | check | no @bytecodealliance/jco package found |
| `build/jco-version` | error | check | jco version does not match the pinned version |
| `build/import` | error | check | component imports an interface outside the box allowlist |
| `build/failed` | error | check | componentize or compile check failed |
| `manifest/api-feature` | error | install, check | a manifest field requires a newer api version than plugin.json declares |
| `manifest/platforms` | error | install, check | platforms is empty, has a repeated value, or names an OS other than macos or windows |
| `manifest/platforms-exec` | error | install, check | platforms lists an OS for which exec names no program |
| `manifest/platforms-unused` | warning | check | exec names a program for an OS that platforms leaves out |
| `manifest/other-os` | error | install, check | the judged OS is not in platforms |
| `manifest/settings-count` | error | install, check | more than 32 settings declared in plugin.json |
| `manifest/secret-default` | error | install, check | a secret setting declares a default value |
| `manifest/required-default` | warning | check | a required setting also declares a default value |
| `manifest/placeholder` | error | install, check | a placeholder is set on a toggle or choice setting, exceeds 64 bytes, or contains control characters |
| `sdk/env-stale` | warning | check | node plugins with a .ts or .mts main: flash/env.d.ts differs from what plugin.json generates |
| `manifest/menu-icon` | warning | check | menuBar.icon PNG header names a color type other than greyscale with alpha |
| `manifest/input-value` | error | install, check | permissions.input has an unknown or repeated value |
| `box/exports` | error | check | box package declares menuBar or permissions.input without the required component export |
| `manifest/oauth-shape` | error | install, check | oauth block fields break shape, scope, setting reference, or https URL rules |
| `manifest/oauth-registration` | error | install, check | oauth registration is unknown, restricted to first-party plugins, or missing required fields |
| `manifest/oauth-hosts` | error | install, check | oauth.custom endpoint host is not declared in permissions.network |
| `oauth/api-host` | warning | check | permissions.network omits an API host used by the declared OAuth registration |
| `manifest/local-network` | error | install, check | permissions.localNetwork breaks loopback or lan host:port rules or exceeds 16 entries |
| `manifest/system-permissions` | error | install, check | permissions.system lists duplicate or invalid system capability names |
| `manifest/data-permissions` | error | install, check | permissions.data lists duplicate or invalid personal-data capability names |
| `manifest/commands` | error | install, check | commands[] breaks id, title, argument, interval, or mode rules |
<!-- /flash:table -->

## Where `typescript` lives

For plugins with a `.ts` or `.mts` main file, `flash check` looks for `typescript` (`>= 5.8`,
supporting `--erasableSyntaxOnly` and `--verbatimModuleSyntax`) in the plugin folder's
`node_modules/` and then in each parent folder's `node_modules/`.

Installing `typescript` in a parent workspace folder rather than inside the plugin folder keeps
`node_modules/` out of the folder Flash hashes at install and before each spawn:

```sh
npm i -D typescript
# or pin the SDK's tested version:
npm i -D --save-exact typescript@7.0.2
```
