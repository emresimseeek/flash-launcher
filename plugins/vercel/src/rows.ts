// Row and page builders for Vercel projects and deployments.

import type { Action, BadgeTone, MetadataEntry, Page, Row, RowBadge } from "#flash";

import type { VercelDeployment, VercelProject } from "./client.ts";

function formatEpochDate(ms: number | undefined): string | undefined {
  if (typeof ms !== "number" || !Number.isFinite(ms) || ms <= 0) return undefined;
  return new Date(ms).toISOString().slice(0, 10);
}

function deploymentState(dep: VercelDeployment): string {
  return (dep.readyState ?? dep.state ?? "UNKNOWN").toUpperCase();
}

function stateTone(state: string): BadgeTone {
  switch (state) {
    case "READY":
      return "success";
    case "BUILDING":
    case "INITIALIZING":
    case "QUEUED":
      return "warning";
    case "ERROR":
      return "danger";
    default:
      return "neutral";
  }
}

function ensureHttps(hostOrUrl: string | undefined): string | undefined {
  if (!hostOrUrl) return undefined;
  return /^https?:\/\//i.test(hostOrUrl) ? hostOrUrl : `https://${hostOrUrl}`;
}

export function buildMissingTokenRow(): Row {
  return {
    id: "setup:vercel-token",
    title: "Add Vercel Access Token",
    subtitle: "Open plugin settings to paste your Vercel access token",
    icon: "key",
    badges: [{ text: "Setup", tone: "warning" }],
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      { kind: "openUrl", title: "Create Vercel Token", url: "https://vercel.com/account/tokens" },
    ],
  };
}

export function buildProjectRow(project: VercelProject): Row {
  const prodAlias = project.targets?.production?.alias?.[0];
  const prodHost = prodAlias ?? project.targets?.production?.url ?? project.latestDeployments?.[0]?.url;
  const prodUrl = ensureHttps(prodHost);
  const dashUrl = `https://vercel.com/dashboard?search=${encodeURIComponent(project.name)}`;
  const framework = project.framework || "Static";
  const latestState = project.targets?.production?.readyState ?? project.latestDeployments?.[0]?.readyState;
  const updated = formatEpochDate(project.updatedAt);

  const badges: RowBadge[] = [{ text: framework, tone: "accent" }];
  if (latestState) {
    badges.push({ text: latestState.toUpperCase(), tone: stateTone(latestState.toUpperCase()) });
  }

  const repoLabel = project.link?.org && project.link?.repo
    ? `${project.link.org}/${project.link.repo}`
    : undefined;

  const metadata: MetadataEntry[] = [
    { label: "Project", text: project.name, url: dashUrl },
    ...(prodUrl ? [{ label: "Production URL", text: prodUrl, url: prodUrl }] : []),
    { label: "Framework", text: framework },
    ...(project.nodeVersion ? [{ label: "Node.js", text: project.nodeVersion }] : []),
    ...(repoLabel ? [{ label: "Repository", text: repoLabel }] : []),
    ...(updated ? [{ label: "Updated", text: updated }] : []),
    { label: "Project ID", text: project.id },
  ];

  const actions: Action[] = [
    ...(prodUrl ? [{ kind: "openUrl" as const, title: "Open Production URL", url: prodUrl, icon: "globe" }] : []),
    {
      kind: "run",
      id: "projectDeployments",
      title: "View Deployments",
      icon: "bolt",
      data: { projectId: project.id, projectName: project.name },
    },
    { kind: "openUrl", title: "Open in Vercel", url: dashUrl, icon: "gear" },
    ...(prodUrl ? [{ kind: "copyText" as const, title: "Copy Production URL", text: prodUrl, icon: "copy" }] : []),
    { kind: "copyText", title: "Copy Project ID", text: project.id, icon: "code" },
    { kind: "pasteText", title: "Paste Project Name", text: project.name },
  ];

  const subtitleParts = [prodHost, repoLabel].filter((v): v is string => Boolean(v));

  return {
    id: `proj:${project.id}`,
    title: project.name,
    subtitle: subtitleParts.length > 0 ? subtitleParts.join(" · ") : project.id,
    accessory: updated,
    section: "Projects",
    icon: "globe",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${project.name}\n\n${prodUrl ? `Production deployment: [${prodHost}](${prodUrl})` : "No production domain assigned yet."}${repoLabel ? `\n\nLinked Git repository: \`${repoLabel}\`` : ""}`,
      metadata,
    },
    actions,
  };
}

export function buildDeploymentRow(dep: VercelDeployment): Row {
  const state = deploymentState(dep);
  const deployUrl = ensureHttps(dep.url);
  const inspectorUrl = ensureHttps(dep.inspectorUrl);
  const target = dep.target === "production" ? "Production" : "Preview";
  const branch = dep.meta?.githubCommitRef?.trim();
  const commitMsg = dep.meta?.githubCommitMessage?.split("\n")[0]?.trim();
  const created = formatEpochDate(dep.created ?? dep.createdAt);
  const creator = dep.creator?.username ?? dep.creator?.email;

  const badges: RowBadge[] = [
    { text: state, tone: stateTone(state) },
    { text: target, tone: target === "Production" ? "purple" : "neutral" },
  ];

  const metadata: MetadataEntry[] = [
    { label: "Project", text: dep.name },
    { label: "State", text: state },
    { label: "Environment", text: target },
    ...(deployUrl
      ? [{ label: target === "Production" ? "Production URL" : "Preview URL", text: deployUrl, url: deployUrl }]
      : []),
    ...(inspectorUrl ? [{ label: "Inspector", text: inspectorUrl, url: inspectorUrl }] : []),
    ...(branch ? [{ label: "Branch", text: branch }] : []),
    ...(creator ? [{ label: "Creator", text: creator }] : []),
    ...(created ? [{ label: "Created", text: created }] : []),
    { label: "Deployment ID", text: dep.uid },
  ];

  const actions: Action[] = [
    ...(deployUrl ? [{ kind: "openUrl" as const, title: "Open Deployment", url: deployUrl, icon: "globe" }] : []),
    ...(inspectorUrl ? [{ kind: "openUrl" as const, title: "Open Inspector", url: inspectorUrl, icon: "search" }] : []),
    ...(deployUrl ? [{ kind: "copyText" as const, title: "Copy Deployment URL", text: deployUrl, icon: "copy" }] : []),
    { kind: "copyText", title: "Copy Deployment ID", text: dep.uid, icon: "code" },
    ...(deployUrl ? [{ kind: "pasteText" as const, title: "Paste Deployment URL", text: deployUrl }] : []),
  ];

  const subtitleParts = [branch, commitMsg].filter((v): v is string => Boolean(v));
  const subtitle = subtitleParts.length > 0 ? subtitleParts.join(" · ") : (dep.url ?? dep.uid);
  const links: string[] = [];
  if (deployUrl) links.push(`[Open ${target}](${deployUrl})`);
  if (inspectorUrl) links.push(`[Build Inspector](${inspectorUrl})`);

  return {
    id: `dep:${dep.uid}`,
    title: dep.name,
    subtitle,
    accessory: created,
    section: target,
    icon: "bolt",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${dep.name} · ${state}\n\n${commitMsg ? `**Commit:** ${commitMsg}\n\n` : ""}${links.join(" · ")}`,
      metadata,
    },
    actions,
  };
}

export function buildProjectDeploymentsPage(
  projectId: string,
  projectName: string,
  deployments: readonly VercelDeployment[],
): Extract<Page, { kind: "list" }> {
  return {
    id: `deployments:${projectId}`,
    kind: "list",
    title: `${projectName} · Deployments`,
    layout: { kind: "list", splitView: true },
    window: "studio",
    rows: deployments.map(buildDeploymentRow),
    emptyView: {
      title: "No deployments found",
      description: `No recent deployments returned for ${projectName}.`,
      icon: "bolt",
    },
  };
}
