# Plugin Settings

Declare settings in `plugin.json` under `"settings"` (at most 32 per plugin). Flash renders a form for them in **Settings > Plugins** and passes the effective values to your plugin in `start(settings, ctx)`.

## Setting types

| `type` | TypeScript type | Notes |
|---|---|---|
| `"text"` | `string` | Up to 4 096 bytes, no NUL. Supports `placeholder`. |
| `"secret"` | `string` | Up to 2 560 bytes, non-empty, no NUL. Stored in the OS keychain, read-only to the plugin, never written to `config.toml`, never logged. Cannot have a `default`. |
| `"number"` | `number` | Finite JSON number; integers stay integers. Supports `placeholder`. |
| `"toggle"` | `boolean` | Drawn as a switch. |
| `"choice"` | `"a" \| "b"` | Non-empty `choices` array of strings. Drawn as a picker. |

## Required settings and `openSettings`

Mark a setting `"required": true` when the plugin cannot run without it. While any required setting has no value (and no `default`), Flash shows **Needs setup** on the plugin's entry row and opens Settings at that plugin with the first missing field focused.

A plugin can also open its own settings page from a row action (`{ "kind": "openSettings", "title": "Configure" }`) or from an action's follow-up (`{ "then": { "kind": "openSettings" } }`).

## Typed settings (`flash/env.d.ts`)

Run `flash sdk` after changing `plugin.json`. It generates `flash/env.d.ts` with a typed `PluginSettings` interface matching your declared keys, types, choices, and optionality. `index.d.ts` re-exports `PluginSettings` and uses it for `start` and `settingsChanged`.

## Live updates vs restart

If your plugin exports `settingsChanged(settings)`, Flash sends the full updated settings object without restarting the process. Otherwise, Flash stops the running process cleanly so the next query starts with the new `start.settings`.

## Example

```ts
import type { Plugin, PluginSettings } from "#flash";

let current: PluginSettings;

export default {
  start(settings) {
    current = settings;
  },
  settingsChanged(settings) {
    current = settings;
  },
  query(text) {
    return [
      {
        id: "echo",
        title: `${current.greeting}: ${text}`,
        actions: [{ kind: "openSettings", title: "Configure" }],
      },
    ];
  },
} satisfies Plugin;
```
