# Music Search

Search tracks, albums, and artists across Apple Music (keyless) and Spotify directly from Flash.

## Commands

| Command | Keyword | Description |
| --- | --- | --- |
| Music Search | `mus` | Search Spotify (when token configured) or Apple Music catalog with tab switching |
| Apple Music & Spotify Catalog | `sp` | Instant catalog search with duration, release date, share links, and URI copy |

## Settings

- **Spotify Access Token** (`secret`): Optional Spotify Web API bearer token. Leave empty for keyless Apple Music search.
- **Storefront Country** (`text`): Optional 2-letter ISO country code (defaults to `US`).

## Permissions

- Network: `itunes.apple.com`, `api.spotify.com`
