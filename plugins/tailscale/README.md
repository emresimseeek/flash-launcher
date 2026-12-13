# Tailscale

Inspect Tailscale devices, copy Tailscale IPv4/IPv6 addresses, MagicDNS hostnames, SSH commands, and exit node CLI commands from Flash.

## Commands

| Command | Keyword | Description |
| --- | --- | --- |
| Tailscale Devices | `ts` | Filter online, offline, and exit-node machines across your tailnet |
| Tailscale Exit Nodes | `tsnet` | View active and advertised exit nodes with one-click CLI switch commands |

## Settings

- **Tailscale API Key** (`secret`): API access token (`tskey-api-...`) stored securely in your OS keychain.
- **Tailnet Name** (`text`): Optional tailnet domain or organization name (defaults to `-`).

## Permissions

- Network: `api.tailscale.com`
