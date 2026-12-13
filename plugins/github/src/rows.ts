// Row and split-view Markdown builders for GitHub repositories, pull requests, and issues.

import type { Action, MetadataEntry, Row, RowBadge } from "#flash";

import type { GitHubIssueItem, GitHubRepo } from "./client.ts";
import { repoNameFromApiUrl } from "./client.ts";

function formatCompactCount(n: number | undefined): string {
  if (typeof n !== "number" || !Number.isFinite(n)) return "0";
  if (n >= 1000) return `${(n / 1000).toFixed(1)}k`;
  return String(n);
}

function shortDate(iso: string | undefined): string | undefined {
  if (typeof iso !== "string" || iso.length < 10) return undefined;
  return iso.slice(0, 10);
}

function trimBody(body: string | null | undefined, max = 1400): string {
  const clean = typeof body === "string" ? body.trim() : "";
  if (clean.length === 0) return "_No description provided._";
  return clean.length > max ? `${clean.slice(0, max)}\n\n…` : clean;
}

export function buildMissingTokenRow(): Row {
  return {
    id: "setup:github-token",
    title: "Add GitHub Personal Access Token",
    subtitle: "Open plugin settings and paste a token to search repositories, PRs, and issues",
    icon: "key",
    badges: [{ text: "Setup", tone: "warning" }],
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      { kind: "openUrl", title: "Create Token on GitHub", url: "https://github.com/settings/tokens" },
    ],
  };
}

export function buildRepoRow(repo: GitHubRepo): Row {
  const badges: RowBadge[] = [];
  if (repo.language) badges.push({ text: repo.language, tone: "accent" });
  if (repo.archived) {
    badges.push({ text: "Archived", tone: "warning" });
  } else if (repo.private) {
    badges.push({ text: "Private", tone: "purple" });
  }

  const stars = formatCompactCount(repo.stargazers_count);
  const forks = formatCompactCount(repo.forks_count);
  const updated = shortDate(repo.updated_at);
  const visibilityFlags: string[] = [repo.private ? "Private" : "Public"];
  if (repo.archived) visibilityFlags.push("Archived");
  if (repo.fork) visibilityFlags.push("Fork");
  const topics = Array.isArray(repo.topics) && repo.topics.length > 0
    ? `\n\n**Topics:** ${repo.topics.slice(0, 8).map((t) => `\`${t}\``).join(" ")}`
    : "";
  const cloneUrl = repo.clone_url ?? `${repo.html_url}.git`;
  const sshUrl = repo.ssh_url ?? `git@github.com:${repo.full_name}.git`;

  const metadata: MetadataEntry[] = [
    { label: "Repository", text: repo.full_name, url: repo.html_url },
    { label: "Visibility", text: visibilityFlags.join(" · ") },
    ...(repo.language ? [{ label: "Language", text: repo.language }] : []),
    { label: "Stars", text: stars },
    { label: "Forks", text: forks },
    { label: "Open Issues", text: String(repo.open_issues_count ?? 0) },
    ...(repo.default_branch ? [{ label: "Default Branch", text: repo.default_branch }] : []),
    ...(updated ? [{ label: "Updated", text: updated }] : []),
  ];

  const actions: Action[] = [
    { kind: "openUrl", title: "Open on GitHub", url: repo.html_url, icon: "globe" },
    { kind: "copyText", title: "Copy HTTPS Clone URL", text: cloneUrl, icon: "copy" },
    { kind: "copyText", title: "Copy SSH Clone URL", text: sshUrl, icon: "code" },
    { kind: "copyText", title: "Copy Repository Name", text: repo.full_name, icon: "copy" },
    { kind: "pasteText", title: "Paste Repository Name", text: repo.full_name },
    { kind: "openUrl", title: "Open Pull Requests", url: `${repo.html_url}/pulls`, icon: "code" },
    { kind: "openUrl", title: "Open Issues", url: `${repo.html_url}/issues`, icon: "doc" },
  ];

  return {
    id: `repo:${repo.id}`,
    title: repo.full_name,
    subtitle: repo.description?.trim() || "No description",
    accessory: `★ ${stars}`,
    section: repo.private ? "Private Repositories" : "Repositories",
    icon: "code",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${repo.full_name}\n\n${repo.description?.trim() || "_No description provided._"}${topics}\n\n\`\`\`bash\ngit clone ${cloneUrl}\n\`\`\``,
      metadata,
    },
    actions,
  };
}

export function buildIssueOrPrRow(item: GitHubIssueItem, kind: "pr" | "issue"): Row {
  const repoFull = repoNameFromApiUrl(item.repository_url);
  const isMerged = kind === "pr" && Boolean(item.pull_request?.merged_at);
  const stateLabel = item.draft
    ? "Draft"
    : isMerged
      ? "Merged"
      : item.state === "open"
        ? "Open"
        : "Closed";
  const stateTone = item.draft
    ? "neutral"
    : isMerged
      ? "purple"
      : item.state === "open"
        ? "success"
        : "danger";

  const badges: RowBadge[] = [{ text: stateLabel, tone: stateTone }];
  const labelNames = (item.labels ?? [])
    .map((l) => l.name?.trim() ?? "")
    .filter((name) => name.length > 0);
  const primaryLabel = labelNames[0];
  if (primaryLabel) {
    badges.push({ text: primaryLabel.slice(0, 24), tone: "neutral" });
  }

  const updated = shortDate(item.updated_at);
  const author = item.user?.login ?? "unknown";
  const numberRef = `#${item.number}`;
  const fullRef = repoFull ? `${repoFull}${numberRef}` : numberRef;
  const checkoutCmd = kind === "pr" ? `gh pr checkout ${item.number}` : undefined;

  const metadata: MetadataEntry[] = [
    { label: kind === "pr" ? "Pull Request" : "Issue", text: fullRef, url: item.html_url },
    ...(repoFull ? [{ label: "Repository", text: repoFull, url: `https://github.com/${repoFull}` }] : []),
    { label: "State", text: stateLabel },
    { label: "Author", text: `@${author}` },
    { label: "Comments", text: String(item.comments ?? 0) },
    ...(updated ? [{ label: "Updated", text: updated }] : []),
    ...(labelNames.length > 0 ? [{ label: "Labels", text: labelNames.join(", ") }] : []),
  ];

  const actions: Action[] = [
    {
      kind: "openUrl",
      title: kind === "pr" ? "Open Pull Request" : "Open Issue",
      url: item.html_url,
      icon: "globe",
    },
    ...(checkoutCmd
      ? [{ kind: "copyText" as const, title: "Copy Checkout Command", text: checkoutCmd, icon: "code" }]
      : []),
    { kind: "copyText", title: "Copy URL", text: item.html_url, icon: "copy" },
    { kind: "copyText", title: "Copy Reference", text: fullRef, icon: "code" },
    { kind: "pasteText", title: "Paste URL", text: item.html_url },
  ];

  const checkoutBlock = checkoutCmd ? `\n\n\`\`\`bash\n${checkoutCmd}\n\`\`\`` : "";

  return {
    id: `${kind}:${item.id}`,
    title: item.title,
    subtitle: repoFull ? `${repoFull} · ${numberRef} · @${author}` : `${numberRef} · @${author}`,
    accessory: updated,
    section: kind === "pr" ? "Pull Requests" : "Issues",
    icon: kind === "pr" ? "code" : "doc",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${item.title}\n\n${trimBody(item.body)}${checkoutBlock}`,
      metadata,
    },
    actions,
  };
}
