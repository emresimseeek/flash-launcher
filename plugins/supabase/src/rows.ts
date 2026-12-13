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

function projectTone(status: string | undefined): BadgeTone {
  const upper = (status ?? "").toUpperCase();
  if (upper.startsWith("ACTIVE")) return "success";
  if (upper === "INACTIVE" || upper === "PAUSED") return "warning";
  if (upper.includes("ERROR") || upper.includes("FAIL")) return "danger";
  return "neutral";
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
  const status = project.status ?? "UNKNOWN";
  const dashUrl = `https://supabase.com/dashboard/project/${encodeURIComponent(ref)}`;
  const sqlUrl = `${dashUrl}/sql/new`;
  const apiUrl = `https://${ref}.supabase.co`;
  const created = shortIso(project.created_at);

  const badges: RowBadge[] = [
    { text: status.replace("ACTIVE_HEALTHY", "Active"), tone: projectTone(status) },
    ...(project.region ? [{ text: project.region, tone: "accent" as const }] : []),
  ];

  const metadata: MetadataEntry[] = [
    { label: "Project", text: project.name, url: dashUrl },
    { label: "Reference", text: ref },
    { label: "Status", text: status },
    ...(project.region ? [{ label: "Region", text: project.region }] : []),
    { label: "API URL", text: apiUrl, url: apiUrl },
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
    { kind: "copyText", title: "Copy API URL", text: apiUrl, icon: "copy" },
    { kind: "pasteText", title: "Paste Project Ref", text: ref },
  ];

  return {
    id: `proj:${ref}`,
    title: project.name,
    subtitle: `${ref}${project.region ? ` · ${project.region}` : ""}`,
    accessory: created,
    section: "Projects",
    icon: "bolt",
    badges: badges.slice(0, 4),
    detail: {
      markdown: `# ${project.name}\n\nAPI Endpoint: \`${apiUrl}\`\n\n[Open Dashboard](${dashUrl}) · [SQL Editor](${sqlUrl})`,
      metadata,
    },
    actions,
  };
}

export function buildFunctionRow(item: ProjectFunctionItem): Row {
  const { projectRef, projectName, fn } = item;
  const invokeUrl = `https://${projectRef}.supabase.co/functions/v1/${encodeURIComponent(fn.slug)}`;
  const dashUrl = `https://supabase.com/dashboard/project/${encodeURIComponent(projectRef)}/functions/${encodeURIComponent(fn.slug)}`;
  const status = (fn.status ?? "ACTIVE").toUpperCase();
  const statusTone: BadgeTone = status === "ACTIVE" ? "success" : "warning";
  const updated = shortEpoch(fn.updated_at ?? fn.created_at);
  const curlCmd = `curl -X POST "${invokeUrl}" -H "Content-Type: application/json" -d '{}'`;

  const badges: RowBadge[] = [
    { text: status, tone: statusTone },
    ...(typeof fn.version === "number" ? [{ text: `v${fn.version}`, tone: "purple" as const }] : []),
    { text: fn.verify_jwt ? "JWT" : "Public", tone: fn.verify_jwt ? "accent" : "neutral" },
  ];

  const metadata: MetadataEntry[] = [
    { label: "Function", text: fn.slug, url: dashUrl },
    { label: "Project", text: `${projectName} (${projectRef})` },
    { label: "Status", text: status },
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
    badges: badges.slice(0, 4),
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
