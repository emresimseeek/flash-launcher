import type { Action, ListFilter, QueryAnswer, Row, RowBadge } from "#flash";
import { foldForMatch, markdownFromPlainText } from "#flash/helpers";
import type { TailscaleDevice } from "./api.ts";

export const REFRESH_ACTION_ID = "refresh-tailscale";

export type DeviceFilterValue = "all" | "online" | "offline" | "exit-nodes";

export function deviceFilter(selected: DeviceFilterValue): ListFilter {
  return {
    placeholder: "Device status",
    style: "tabs",
    selected,
    options: [
      { value: "all", title: "All" },
      { value: "online", title: "Online" },
      { value: "offline", title: "Offline" },
      { value: "exit-nodes", title: "Exit Nodes" },
    ],
  };
}

export function missingTailscaleKeyAnswer(): QueryAnswer {
  return {
    rows: [],
    layout: { kind: "list", splitView: true },
    window: "studio",
    emptyView: {
      title: "Connect Tailscale in Settings",
      description:
        "Add a Tailscale API key (tskey-api-...) in Plugin Settings to inspect devices, MagicDNS names, and exit nodes.",
      icon: "key",
    },
  };
}

function formatLastSeen(iso: string): string {
  if (!iso) return "Unknown";
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return iso;
  return new Date(parsed).toISOString().slice(0, 16).replace("T", " ") + " UTC";
}

function matchesDeviceFilter(device: TailscaleDevice, filter: DeviceFilterValue): boolean {
  if (filter === "online") return device.online;
  if (filter === "offline") return !device.online;
  if (filter === "exit-nodes") return device.isExitNode || device.exitNodeAdvertised;
  return true;
}

export function buildDeviceRows(
  devices: readonly TailscaleDevice[],
  query: string,
  filter: DeviceFilterValue,
  exitNodesCommand: boolean,
): Row[] {
  const effectiveFilter: DeviceFilterValue = exitNodesCommand ? "exit-nodes" : filter;
  const folded = foldForMatch(query.trim());

  const filtered = devices.filter((dev) => {
    if (!matchesDeviceFilter(dev, effectiveFilter)) {
      return false;
    }
    if (!folded) {
      return true;
    }
    const haystack = foldForMatch(
      `${dev.hostname} ${dev.name} ${dev.ipv4} ${dev.ipv6} ${dev.os} ${dev.user} ${dev.tags.join(" ")}`,
    );
    return haystack.includes(folded);
  });

  const sorted = [...filtered].sort((a, b) => {
    if (exitNodesCommand && a.isExitNode !== b.isExitNode) {
      return a.isExitNode ? -1 : 1;
    }
    if (a.online !== b.online) {
      return a.online ? -1 : 1;
    }
    return a.hostname.localeCompare(b.hostname);
  });

  return sorted.map((dev): Row => {
    const badges: RowBadge[] = [
      { text: dev.online ? "Online" : "Offline", tone: dev.online ? "success" : "neutral" },
    ];
    if (dev.isExitNode) {
      badges.push({ text: "Exit Node", tone: "accent" });
    } else if (dev.exitNodeAdvertised) {
      badges.push({ text: "Exit Advertised", tone: "warning" });
    }
    if (dev.updateAvailable && badges.length < 3) {
      badges.push({ text: "Update", tone: "orange" });
    }

    const adminUrl = dev.ipv4
      ? `https://login.tailscale.com/admin/machines/${encodeURIComponent(dev.ipv4)}`
      : "https://login.tailscale.com/admin/machines";
    const exitCmd = dev.ipv4
      ? `tailscale set --exit-node=${dev.ipv4}`
      : `tailscale set --exit-node=${dev.hostname}`;
    const sshCmd = `ssh ${dev.name || dev.ipv4 || dev.hostname}`;

    const cliLines = [sshCmd];
    if (dev.isExitNode || dev.exitNodeAdvertised) {
      cliLines.push(exitCmd);
    }

    const mdLines = [
      `### ${markdownFromPlainText(dev.hostname)}`,
      [
        dev.online ? "**Online**" : "**Offline**",
        dev.os !== "unknown" ? dev.os : "",
        dev.clientVersion ? `v${dev.clientVersion}` : "",
      ]
        .filter(Boolean)
        .join(" · "),
      `\`\`\`bash\n${cliLines.join("\n")}\n\`\`\``,
      dev.tags.length > 0 ? `**Tags:** ${dev.tags.map((t) => `\`${t}\``).join(", ")}` : "",
      dev.enabledRoutes.length > 0
        ? `**Enabled Routes:** ${dev.enabledRoutes.map((r) => `\`${r}\``).join(", ")}`
        : "",
    ].filter(Boolean);

    const actions: Action[] = [];
    if (exitNodesCommand) {
      actions.push({ kind: "copyText", title: "Copy Exit Node CLI", text: exitCmd, icon: "code" });
      actions.push({ kind: "pasteText", title: "Paste Exit Node CLI", text: exitCmd, icon: "doc" });
    }
    if (dev.ipv4) {
      actions.push({ kind: "copyText", title: "Copy Tailscale IPv4", text: dev.ipv4, icon: "copy" });
      actions.push({ kind: "pasteText", title: "Paste Tailscale IPv4", text: dev.ipv4, icon: "doc" });
    }
    actions.push({ kind: "copyText", title: "Copy MagicDNS Name", text: dev.name, icon: "globe" });
    actions.push({ kind: "copyText", title: "Copy SSH Command", text: sshCmd, icon: "code" });
    if (!exitNodesCommand && (dev.isExitNode || dev.exitNodeAdvertised)) {
      actions.push({ kind: "copyText", title: "Copy Exit Node CLI", text: exitCmd, icon: "bolt" });
    }
    actions.push({ kind: "openUrl", title: "Open in Admin Console", url: adminUrl, target: "browser", icon: "link" });
    actions.push({ kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Devices", icon: "refresh" });

    return {
      id: `device:${dev.id}`,
      title: dev.hostname,
      subtitle: dev.ipv4 ? `${dev.ipv4} · ${dev.name}` : dev.name,
      accessory: dev.os,
      section: exitNodesCommand
        ? dev.isExitNode
          ? "Active Exit Nodes"
          : "Advertised Exit Nodes"
        : dev.online
          ? "Online Devices"
          : "Offline Devices",
      icon: dev.isExitNode ? "globe" : "server",
      badges,
      detail: {
        markdown: mdLines.join("\n\n"),
        metadata: [
          { label: "Status", text: dev.online ? "Connected" : "Offline" },
          { label: "IPv4", text: dev.ipv4 || "None" },
          ...(dev.ipv6 ? [{ label: "IPv6", text: dev.ipv6 }] : []),
          { label: "MagicDNS", text: dev.name },
          { label: "OS", text: dev.os },
          ...(dev.clientVersion ? [{ label: "Client", text: dev.clientVersion }] : []),
          ...(dev.user ? [{ label: "Owner", text: dev.user }] : []),
          { label: "Last Seen", text: formatLastSeen(dev.lastSeen) },
          { label: "Admin", text: "Open Machine", url: adminUrl },
        ],
      },
      actions,
    };
  });
}
