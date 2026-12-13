// Row and drill-down page builders for Supabase projects and Edge Functions.

import type { Action, BadgeTone, MetadataEntry, Page, Row, RowBadge } from "#flash";

import {
  projectRefOf,
  type ProjectFunctionItem,
  type SupabaseFunction,
  type SupabaseProject,
} from "./client.ts";

function shortIso(iso: string | undefined): string | undefined {
  return typeof iso === "string" && iso.length >= 10 ? iso.slice(0, 10) : undefined;
}

function shortEpoch(ms: number | undefined): string | undefined {
  if (typeof ms !== "number" || !Number.isFinite(ms) || ms <= 0) return undefined;
  return new Date(ms).toISOString().slice(0, 10);
}

function formatProjectStatus(status: string | undefined): { label: string; tone: BadgeTone } {
  const upper = (status ?? "").toUpperCase();
  if (upper === "ACTIVE_HEALTHY") return { label: "Healthy", tone: "success" };
  if (upper === "ACTIVE_UNHEALTHY") return { label: "Unhealthy", tone: "danger" };
  if (upper === "INACTIVE" || upper === "PAUSED") return { label: "Paused", tone: "warning" };
  if (upper.includes("ERROR") || upper.includes("FAIL")) return { label: "Error", tone: "danger" };
  if (upper.startsWith("ACTIVE")) return { label: "Active", tone: "success" };
  if (upper === "COMING_UP" || upper === "RESTORING" || upper === "UPGRADING" || upper === "PAUSING") {
    const label = upper
      .toLowerCase()
      .split("_")
      .map((part) => `${part.charAt(0).toUpperCase()}${part.slice(1)}`)
      .join(" ");
    return { label, tone: "warning" };
  }
  return { label: status?.trim() || "Unknown", tone: "neutral" };
}

export function buildMissingTokenRow(): Row {
  return {
    id: "setup:supabase-token",
    title: "Add Supabase Personal Access Token",
    subtitle: "Open plugin settings to paste your Supabase Management API token",
    icon: "key",
    badges: [{ text: "Setup", tone: "warning" }],
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      {
        kind: "openUrl",
        title: "Open Supabase Access Tokens",
        url: "https://supabase.com/dashboard/account/tokens",
      },
    ],
  };
}

export function buildProjectRow(project: SupabaseProject): Row {
  const ref = projectRefOf(project);
  const { label: statusLabel, tone: statusTone } = formatProjectStatus(project.status);
  const dashUrl = `https://supabase.com/dashboard/project/${encodeURIComponent(ref)}`;
  const sqlUrl = `${dashUrl}/sql/new`;
  const apiUrl = `https://${ref}.supabase.co`;
  const restUrl = `${apiUrl}/rest/v1`;
  const dbHost = project.database?.host ?? `db.${ref}.supabase.co`;
  const created = shortIso(project.created_at);
  const pgMajor = project.database?.version?.split(".")[0];

  const badges: RowBadge[] = [
    { text: statusLabel, tone: statusTone },
    ...(pgMajor ? [{ text: `PG ${pgMajor}`, tone: "accent" as const }] : []),
  ];

  const metadata: MetadataEntry[] = [
    { label: "Project", text: project.name, url: dashUrl },
    { label: "Reference", text: ref },
    { label: "Status", text: statusLabel },
    ...(project.region ? [{ label: "Region", text: project.region }] : []),
    ...(project.organization_id ? [{ label: "Organization", text: project.organization_id }] : []),
    { label: "REST Endpoint", text: restUrl, url: restUrl },
    { label: "Postgres Host", text: dbHost },
    ...(project.database?.version ? [{ label: "Postgres", text: project.database.version }] : []),
    ...(created ? [{ label: "Created", text: created }] : []),
  ];

  const actions: Action[] = [
    { kind: "openUrl", title: "Open Dashboard", url: dashUrl, icon: "globe" },
    {
      kind: "run",
      id: "inspectFunctions",
      title: "Inspect Edge Functions",
      icon: "bolt",
      data: { projectRef: ref, projectName: project.name },
    },
    { kind: "openUrl", title: "Open SQL Editor", url: sqlUrl, icon: "code" },
    { kind: "copyText", title: "Copy Project Ref", text: ref, icon: "copy" },
    { kind: "copyText", title: "Copy URL", text: apiUrl, icon: "copy" },
    { kind: "copyText", title: "Copy REST Endpoint", text: restUrl, icon: "code" },
    { kind: "pasteText", title: "Paste Project Ref", text: ref },
  ];

  const subtitleParts = [project.region, project.organization_id ?? ref].filter(
    (v): v is string => Boolean(v && v.trim().length > 0),
  );

  return {
    id: `proj:${ref}`,
    title: project.name,
    subtitle: subtitleParts.join(" · "),
    accessory: created,
    section: "Projects",
    icon: "bolt",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${project.name}\n\nREST API: \`${restUrl}\` · Postgres: \`${dbHost}\`\n\n\`\`\`bash\nsupabase link --project-ref ${ref}\n\`\`\`\n\n[Open Dashboard](${dashUrl}) · [SQL Editor](${sqlUrl})`,
      metadata,
    },
    actions,
  };
}

export function buildFunctionRow(item: ProjectFunctionItem): Row {
  const { projectRef, projectName, fn } = item;
  const invokeUrl = `https://${projectRef}.supabase.co/functions/v1/${encodeURIComponent(fn.slug)}`;
  const dashUrl = `https://supabase.com/dashboard/project/${encodeURIComponent(projectRef)}/functions/${encodeURIComponent(fn.slug)}`;
  const rawStatus = (fn.status ?? "ACTIVE").toUpperCase();
  const statusLabel = rawStatus === "ACTIVE"
    ? "Active"
    : rawStatus === "REMOVED"
      ? "Removed"
      : `${rawStatus.charAt(0)}${rawStatus.slice(1).toLowerCase()}`;
  const statusTone: BadgeTone = rawStatus === "ACTIVE"
    ? "success"
    : rawStatus === "REMOVED" || rawStatus.includes("ERROR")
      ? "danger"
      : "warning";
  const updated = shortEpoch(fn.updated_at ?? fn.created_at);
  const curlCmd = `curl -X POST "${invokeUrl}" -H "Content-Type: application/json" -d '{}'`;

  const badges: RowBadge[] = [
    { text: statusLabel, tone: statusTone },
    { text: fn.verify_jwt ? "JWT" : "Public", tone: fn.verify_jwt ? "accent" : "neutral" },
    ...(typeof fn.version === "number" ? [{ text: `v${fn.version}`, tone: "purple" as const }] : []),
  ];

  const metadata: MetadataEntry[] = [
    { label: "Function", text: fn.slug, url: dashUrl },
    { label: "Project", text: `${projectName} (${projectRef})` },
    { label: "Status", text: statusLabel },
    ...(typeof fn.version === "number" ? [{ label: "Version", text: `v${fn.version}` }] : []),
    { label: "Verify JWT", text: fn.verify_jwt ? "Enabled" : "Disabled" },
    { label: "Invoke URL", text: invokeUrl, url: invokeUrl },
    ...(updated ? [{ label: "Updated", text: updated }] : []),
  ];

  const actions: Action[] = [
    { kind: "openUrl", title: "Open in Dashboard", url: dashUrl, icon: "globe" },
    { kind: "copyText", title: "Copy Invoke URL", text: invokeUrl, icon: "copy" },
    { kind: "copyText", title: "Copy Curl Command", text: curlCmd, icon: "code" },
    { kind: "copyText", title: "Copy Function Slug", text: fn.slug, icon: "copy" },
    { kind: "pasteText", title: "Paste Invoke URL", text: invokeUrl },
  ];

  return {
    id: `fn:${projectRef}:${fn.id}`,
    title: fn.name || fn.slug,
    subtitle: `${projectName} · /functions/v1/${fn.slug}`,
    accessory: updated,
    section: projectName,
    icon: "code",
    badges: badges.slice(0, 3),
    detail: {
      markdown: `# ${fn.name || fn.slug}\n\nEndpoint: \`${invokeUrl}\`\n\n\`\`\`bash\n${curlCmd}\n\`\`\``,
      metadata,
    },
    actions,
  };
}

export function buildProjectFunctionsPage(
  projectRef: string,
  projectName: string,
  functions: readonly SupabaseFunction[],
): Extract<Page, { kind: "list" }> {
  return {
    id: `functions:${projectRef}`,
    kind: "list",
    title: `${projectName} · Edge Functions`,
    layout: { kind: "list", splitView: true },
    window: "studio",
    rows: functions.map((fn) => buildFunctionRow({ projectRef, projectName, fn })),
    emptyView: {
      title: "No Edge Functions deployed",
      description: `No Edge Functions were returned for ${projectName}.`,
      icon: "code",
    },
  };
}
