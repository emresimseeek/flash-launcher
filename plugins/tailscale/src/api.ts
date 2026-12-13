import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError } from "#flash/helpers";

export const TAILSCALE_API_BASE = "https://api.tailscale.com/api/v2";

export interface TailscaleDevice {
  readonly id: string;
  readonly name: string;
  readonly hostname: string;
  readonly os: string;
  readonly addresses: readonly string[];
  readonly ipv4: string;
  readonly ipv6: string;
  readonly user: string;
  readonly lastSeen: string;
  readonly online: boolean;
  readonly authorized: boolean;
  readonly isExternal: boolean;
  readonly clientVersion: string;
  readonly updateAvailable: boolean;
  readonly tags: readonly string[];
  readonly advertisedRoutes: readonly string[];
  readonly enabledRoutes: readonly string[];
  readonly isExitNode: boolean;
  readonly exitNodeAdvertised: boolean;
}

interface RawTailscaleDevicesResponse {
  readonly devices?: readonly RawTailscaleDevice[];
}

interface RawTailscaleDevice {
  readonly id?: string;
  readonly nodeId?: string;
  readonly name?: string;
  readonly hostname?: string;
  readonly os?: string;
  readonly addresses?: readonly string[];
  readonly user?: string;
  readonly lastSeen?: string;
  readonly connectedToControl?: boolean;
  readonly authorized?: boolean;
  readonly isExternal?: boolean;
  readonly clientVersion?: string;
  readonly updateAvailable?: boolean;
  readonly tags?: readonly string[];
  readonly advertisedRoutes?: readonly string[];
  readonly enabledRoutes?: readonly string[];
}

export function apiKeyCacheTag(apiKey: string, tailnet: string): string {
  const input = `${tailnet || "-"}\0${apiKey}`;
  let hash = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

function hasDefaultRoute(routes: readonly string[]): boolean {
  return routes.some((r) => r === "0.0.0.0/0" || r === "::/0");
}

function isOnlineDevice(raw: RawTailscaleDevice, nowMs: number): boolean {
  if (typeof raw.connectedToControl === "boolean") {
    return raw.connectedToControl;
  }
  if (typeof raw.lastSeen === "string" && raw.lastSeen.length > 0) {
    const parsed = Date.parse(raw.lastSeen);
    if (!Number.isNaN(parsed)) {
      return nowMs - parsed <= 5 * 60 * 1000;
    }
  }
  return false;
}

export async function listTailscaleDevices(
  apiKey: string,
  tailnet: string,
  ctx: Pick<QueryContext, "signal">,
  nowMs = Date.now(),
): Promise<TailscaleDevice[]> {
  const resolvedTailnet = tailnet.trim() || "-";
  const url = `${TAILSCALE_API_BASE}/tailnet/${encodeURIComponent(resolvedTailnet)}/devices?fields=all`;
  const response = await fetchWithTimeout(
    url,
    {
      method: "GET",
      headers: {
        Authorization: `Bearer ${apiKey}`,
        Accept: "application/json",
      },
    },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const body = (await response.json()) as RawTailscaleDevicesResponse;
  const rawList = Array.isArray(body?.devices) ? body.devices : [];
  const devices: TailscaleDevice[] = [];

  for (const item of rawList) {
    if (!item || typeof item !== "object") {
      continue;
    }
    const id =
      typeof item.id === "string" && item.id.length > 0
        ? item.id
        : typeof item.nodeId === "string"
          ? item.nodeId
          : "";
    if (!id) {
      continue;
    }
    const addresses: string[] = Array.isArray(item.addresses)
      ? item.addresses.filter((a: unknown): a is string => typeof a === "string" && a.length > 0)
      : [];
    const ipv4 = addresses.find((a) => !a.includes(":")) ?? addresses[0] ?? "";
    const ipv6 = addresses.find((a) => a.includes(":")) ?? "";
    const advertisedRoutes: string[] = Array.isArray(item.advertisedRoutes)
      ? item.advertisedRoutes.filter((r: unknown): r is string => typeof r === "string")
      : [];
    const enabledRoutes: string[] = Array.isArray(item.enabledRoutes)
      ? item.enabledRoutes.filter((r: unknown): r is string => typeof r === "string")
      : [];
    const tags: string[] = Array.isArray(item.tags)
      ? item.tags.filter((t: unknown): t is string => typeof t === "string")
      : [];
    const fqdn = typeof item.name === "string" ? item.name.replace(/\.$/, "") : "";
    const hostname =
      typeof item.hostname === "string" && item.hostname.length > 0
        ? item.hostname
        : fqdn.split(".")[0] || id;

    devices.push({
      id,
      name: fqdn || hostname,
      hostname,
      os: typeof item.os === "string" && item.os.length > 0 ? item.os : "unknown",
      addresses,
      ipv4,
      ipv6,
      user: typeof item.user === "string" ? item.user : "",
      lastSeen: typeof item.lastSeen === "string" ? item.lastSeen : "",
      online: isOnlineDevice(item, nowMs),
      authorized: item.authorized !== false,
      isExternal: item.isExternal === true,
      clientVersion: typeof item.clientVersion === "string" ? item.clientVersion : "",
      updateAvailable: item.updateAvailable === true,
      tags,
      advertisedRoutes,
      enabledRoutes,
      isExitNode: hasDefaultRoute(enabledRoutes),
      exitNodeAdvertised: hasDefaultRoute(advertisedRoutes),
    });
  }

  return devices;
}
