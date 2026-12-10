# Versions

The plugin protocol uses a `MAJOR.MINOR` version (`api` in `plugin.json`, currently `"1.0"`).

- A plugin declares the lowest `api` version it needs.
- Flash accepts any plugin whose `api` is less than or equal to Flash's own `api` version within
  the same major version.
- A plugin asking for a newer `api` than the installed Flash is refused with a "needs a newer
  Flash" error rather than failing at runtime.
- Additive fields and message types bump the minor version; breaking protocol changes would bump
  the major version (`2.0`).

The `flash/` folder inside a plugin carries the SDK copy for that Flash version. Run `flash sdk`
after updating Flash to refresh it; `flash check` warns (`sdk/stale`) when the copy differs.
