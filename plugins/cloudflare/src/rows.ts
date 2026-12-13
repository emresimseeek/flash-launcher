// Row and drill-down page builders for Cloudflare Workers, DNS, and Pages.

import type { Action, BadgeTone, MetadataEntry, Page, Row, RowBadge } from "#flash";

import type {
  CfDnsRecord,
  CfPagesProject,
  CfWorkerScript,
  CfZone,
} from "./client.ts";

function shortDate(iso: string | undefined): string | undefined {
  return typeof iso === "string" && iso.length >= 10 ? iso.slice(0, 10) : undefined;
}

export function buildMissingTokenRow(): Row {
  return {
    id: "setup:cf-token",
    title: "Add Cloudflare API Token",
    subtitle: "Open plugin settings to paste your Cloudflare API token",
    icon: "key",
    badges: [{ text: "Setup", tone: "warning" }],
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      { kind: "openUrl", title: "Create Cloudflare Token", url: "https://dash.cloudflare.com/profile/api-tokens" },
    ],
  };
}

export function buildWorkerRow(worker: CfWorkerScript, accountId: string): Row {
  const dashUrl = `https://dash.cloudflare.com/${encodeURIComponent(accountId)}/workers/services/view/${encodeURIComponent(worker.id)}`;
  const modified = shortDate(worker.modified_on);
  const handlers = Array.isArray(worker.handlers) && worker.handlers.length > 0
    ? worker.handlers.join(", ")
    : "fetch";
  const format = worker.script_format === "sw" ? "Service Worker" : "ES Module";
  const tailCmd = `npx wrangler tail ${worker.id}`;

  const badges: RowBadge[] = [
    { text: format, tone: "accent" },
    ...(worker.usage_model ? [{ text: worker.usage_model, tone: "neutral" as const }] : []),
  ];

  const metadata: MetadataEntry[] = [
    { label: "Worker", text: worker.id, url: dashUrl },
    { label: "Format", text: format },
    { label: "Handlers", text: handlers },
    ...(worker.compatibility_date ? [{ label: "Compat Date", text: worker.compatibility_date }] : []),
    ...(modified ? [{ label: "Modified", text: modified }] : []),
  ];

  const actions: Action[] = [
    { kind: "openUrl", title: "Open in Cloudflare Dashboard", url: dashUrl, icon: "globe" },
    { kind: "copyText", title: "Copy Wrangler Tail Command", text: tailCmd, icon: "code" },
    { kind: "copyText", title: "Copy Worker Name", text: worker.id, icon: "copy" },
    { kind: "pasteText", title: "Paste Worker Name", text: worker.id },
  ];

  return {
    id: `worker:${worker.id}`,
    title: worker.id,
    subtitle: `${format} · handlers: ${handlers}`,
    accessory: modified,
    section: "Workers",
    icon: "bolt",
    badges: badges.slice(0, 4),
    detail: {
      markdown: `# ${worker.id}\n\nCloudflare Worker script deployed in account \`${accountId}\`.\n\n\`\`\`bash\n${tailCmd}\n\`\`\``,
      metadata,
    },
    actions,
  };
}

export function buildZoneRow(zone: CfZone): Row {
  const status = zone.paused ? "Paused" : zone.status ?? "active";
  const tone: BadgeTone = zone.paused
    ? "warning"
    : status === "active"
      ? "success"
      : "neutral";
  const accountSegment = zone.account?.id ? `${encodeURIComponent(zone.account.id)}/` : "";
  const dashUrl = `https://dash.cloudflare.com/${accountSegment}${encodeURIComponent(zone.name)}/dns/records`;
  const modified = shortDate(zone.modified_on);

  const badges: RowBadge[] = [
    { text: status, tone },
    ...(zone.plan?.name ? [{ text: zone.plan.name.slice(0, 24), tone: "neutral" as const }] : []),
  ];

  const ns = Array.isArray(zone.name_servers) ? zone.name_servers.join(", ") : "";
  const metadata: MetadataEntry[] = [
    { label: "Domain", text: zone.name, url: dashUrl },
    { label: "Status", text: status },
    { label: "Zone ID", text: zone.id },
    ...(zone.plan?.name ? [{ label: "Plan", text: zone.plan.name }] : []),
    ...(ns ? [{ label: "Nameservers", text: ns }] : []),
    ...(modified ? [{ label: "Modified", text: modified }] : []),
  ];

  const actions: Action[] = [
    {
      kind: "run",
      id: "inspectDns",
      title: "Inspect DNS Records",
      icon: "search",
      data: { zoneId: zone.id, zoneName: zone.name, dashUrl },
    },
    { kind: "openUrl", title: "Open DNS in Dashboard", url: dashUrl, icon: "globe" },
    { kind: "copyText", title: "Copy Zone ID", text: zone.id, icon: "copy" },
    { kind: "copyText", title: "Copy Domain", text: zone.name, icon: "copy" },
  ];

  return {
    id: `zone:${zone.id}`,
    title: zone.name,
    subtitle: `${status}${zone.plan?.name ? ` · ${zone.plan.name}` : ""}`,
    accessory: modified,
    section: "DNS Zones",
    icon: "globe",
    badges: badges.slice(0, 4),
    detail: {
      markdown: `# ${zone.name}\n\nPress **Inspect DNS Records** to browse all DNS records for this zone.${ns ? `\n\n**Nameservers:** \`${ns}\`` : ""}`,
      metadata,
    },
    actions,
  };
}

export function buildDnsRecordsPage(
  zoneId: string,
  zoneName: string,
  records: readonly CfDnsRecord[],
  dashUrl: string,
): Extract<Page, { kind: "list" }> {
  const rows: Row[] = records.map((rec) => {
    const ttlLabel = rec.ttl === 1 || rec.ttl === undefined ? "Auto" : `${rec.ttl}s`;
    const badges: RowBadge[] = [
      { text: rec.type, tone: "accent" },
      { text: rec.proxied ? "Proxied" : "DNS Only", tone: rec.proxied ? "orange" : "neutral" },
    ];
    const metadata: MetadataEntry[] = [
      { label: "Type", text: rec.type },
      { label: "Name", text: rec.name },
      { label: "Content", text: rec.content },
      { label: "TTL", text: ttlLabel },
      { label: "Proxy", text: rec.proxied ? "Proxied (Orange Cloud)" : "DNS Only" },
      ...(rec.comment ? [{ label: "Comment", text: rec.comment }] : []),
    ];
    return {
      id: `dns:${rec.id}`,
      title: rec.name,
      subtitle: `${rec.type} → ${rec.content}`,
      accessory: ttlLabel,
      section: rec.type,
      icon: "globe",
      badges,
      detail: {
        markdown: `# ${rec.type} ${rec.name}\n\n\`\`\`\n${rec.content}\n\`\`\``,
        metadata,
      },
      actions: [
        { kind: "copyText", title: "Copy Record Value", text: rec.content, icon: "copy" },
        { kind: "copyText", title: "Copy Hostname", text: rec.name, icon: "copy" },
        { kind: "pasteText", title: "Paste Record Value", text: rec.content },
        { kind: "openUrl", title: "Open Zone in Dashboard", url: dashUrl, icon: "globe" },
      ],
    };
  });

  return {
    id: `dns-records:${zoneId}`,
    kind: "list",
    title: `${zoneName} · DNS Records`,
    layout: { kind: "list", splitView: true },
    window: "studio",
    rows,
    actions: [{ kind: "openUrl", title: "Open in Dashboard", url: dashUrl, icon: "globe" }],
    emptyView: {
      title: "No DNS records found",
      description: `Zone ${zoneName} has no returned DNS records.`,
      icon: "globe",
    },
  };
}

export function buildPagesRow(project: CfPagesProject, accountId: string): Row {
  const dashUrl = `https://dash.cloudflare.com/${encodeURIComponent(accountId)}/pages/view/${encodeURIComponent(project.name)}`;
  const liveHost = project.domains?.[0] ?? project.subdomain ?? `${project.name}.pages.dev`;
  const liveUrl = liveHost.startsWith("http") ? liveHost : `https://${liveHost}`;
  const stageStatus = project.latest_deployment?.latest_stage?.status ?? "unknown";
  const statusTone: BadgeTone = stageStatus === "success"
    ? "success"
    : stageStatus === "failure"
      ? "danger"
      : stageStatus === "active"
        ? "warning"
        : "neutral";
  const commitMsg = project.latest_deployment?.deployment_trigger?.metadata?.commit_message?.trim();
  const branch = project.latest_deployment?.deployment_trigger?.metadata?.branch ?? project.production_branch ?? "main";
  const deployedAt = shortDate(project.latest_deployment?.created_on ?? project.created_on);

  const badges: RowBadge[] = [
    { text: stageStatus, tone: statusTone },
    { text: branch.slice(0, 24), tone: "purple" },
  ];

  const metadata: MetadataEntry[] = [
    { label: "Project", text: project.name, url: dashUrl },
    { label: "Live URL", text: liveUrl, url: liveUrl },
    { label: "Branch", text: branch },
    { label: "Latest Build", text: stageStatus },
    ...(project.domains && project.domains.length > 0
      ? [{ label: "Domains", text: project.domains.join(", ") }]
      : []),
    ...(deployedAt ? [{ label: "Updated", text: deployedAt }] : []),
  ];

  const actions: Action[] = [
    { kind: "openUrl", title: "Open Live Site", url: liveUrl, icon: "globe" },
    { kind: "openUrl", title: "Open in Dashboard", url: dashUrl, icon: "gear" },
    { kind: "copyText", title: "Copy Live URL", text: liveUrl, icon: "copy" },
    { kind: "copyText", title: "Copy Project Name", text: project.name, icon: "copy" },
    { kind: "pasteText", title: "Paste Live URL", text: liveUrl },
  ];

  return {
    id: `pages:${project.id ?? project.name}`,
    title: project.name,
    subtitle: `${liveHost} · ${branch}${commitMsg ? ` · ${commitMsg}` : ""}`,
    accessory: deployedAt,
    section: "Pages Projects",
    icon: "globe",
    badges: badges.slice(0, 4),
    detail: {
      markdown: `# ${project.name}\n\nLive at [${liveHost}](${liveUrl}).${commitMsg ? `\n\n**Latest commit:** ${commitMsg}` : ""}`,
      metadata,
    },
    actions,
  };
}
