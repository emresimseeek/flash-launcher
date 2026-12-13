// Row builders for npm packages, Rust crates, and quick-search landing suggestions.

import type { Action, MetadataEntry, Row, RowBadge } from "#flash";

import type { CrateResult, NpmPackageResult } from "./client.ts";

function formatDownloads(n: number | null | undefined): string {
  if (typeof n !== "number" || !Number.isFinite(n)) return "0";
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function shortDate(iso: string | undefined): string | undefined {
  return typeof iso === "string" && iso.length >= 10 ? iso.slice(0, 10) : undefined;
}

function safeHttps(url: string | null | undefined): string | undefined {
  return typeof url === "string" && /^https?:\/\//i.test(url) ? url : undefined;
}

interface QuickPkg {
  readonly name: string;
  readonly ecosystem: "npm" | "crates";
  readonly description: string;
}

const POPULAR_SUGGESTIONS: readonly QuickPkg[] = [
  { name: "typescript", ecosystem: "npm", description: "Typed superset of JavaScript" },
  { name: "zod", ecosystem: "npm", description: "TypeScript-first schema validation" },
  { name: "vite", ecosystem: "npm", description: "Fast frontend build tool and dev server" },
  { name: "serde", ecosystem: "crates", description: "Generic serialization/deserialization framework for Rust" },
  { name: "tokio", ecosystem: "crates", description: "Event-driven asynchronous runtime for Rust" },
  { name: "clap", ecosystem: "crates", description: "Command-line argument parser for Rust" },
];

export function buildSuggestionRows(mode: "search" | "npm" | "crates"): Row[] {
  return POPULAR_SUGGESTIONS.filter((s) => mode === "search" || s.ecosystem === mode).map((s) => {
    const installSnippet = s.ecosystem === "npm" ? `npm i ${s.name}` : `cargo add ${s.name}`;
    return {
      id: `suggest:${s.ecosystem}:${s.name}`,
      title: s.name,
      subtitle: s.description,
      accessory: s.ecosystem === "npm" ? "npm i" : "cargo add",
      section: "Popular Searches",
      icon: "search",
      badges: [
        { text: s.ecosystem === "npm" ? "npm" : "crates.io", tone: s.ecosystem === "npm" ? "danger" : "orange" },
      ],
      detail: {
        markdown: `# ${s.name}\n\n${s.description}\n\n\`\`\`bash\n${installSnippet}\n\`\`\`\n\nPress Enter to search for \`${s.name}\`.`,
      },
      actions: [
        { kind: "setQuery", title: `Search “${s.name}”`, text: s.name, icon: "search" },
        { kind: "copyText", title: `Copy ${installSnippet}`, text: installSnippet, icon: "copy" },
      ],
    };
  });
}

export function buildNpmRow(item: NpmPackageResult): Row {
  const pkg = item.package;
  const npmUrl = safeHttps(pkg.links?.npm) ?? `https://www.npmjs.com/package/${encodeURIComponent(pkg.name)}`;
  const repoUrl = safeHttps(pkg.links?.repository);
  const homeUrl = safeHttps(pkg.links?.homepage);
  const installCmd = `npm i ${pkg.name}`;
  const pnpmCmd = `pnpm add ${pkg.name}`;
  const pkgJsonEntry = `"${pkg.name}": "^${pkg.version}"`;
  const published = shortDate(pkg.date);
  const rawDownloads = item.downloads?.weekly ?? item.downloads?.monthly;
  const formattedDl = typeof rawDownloads === "number" && Number.isFinite(rawDownloads)
    ? formatDownloads(rawDownloads)
    : undefined;
  const scorePct = typeof item.score?.final === "number"
    ? `${Math.round(item.score.final * 100)}%`
    : undefined;

  const badges: RowBadge[] = [
    { text: "npm", tone: "danger" },
    { text: `v${pkg.version}`, tone: "accent" },
  ];

  const keywords = Array.isArray(pkg.keywords) && pkg.keywords.length > 0
    ? `\n\n**Keywords:** ${pkg.keywords.slice(0, 8).map((k) => `\`${k}\``).join(" ")}`
    : "";

  const metadata: MetadataEntry[] = [
    { label: "Package", text: pkg.name, url: npmUrl },
    { label: "Version", text: pkg.version },
    ...(formattedDl ? [{ label: "Downloads", text: formattedDl }] : []),
    ...(pkg.publisher?.username ? [{ label: "Publisher", text: pkg.publisher.username }] : []),
    ...(published ? [{ label: "Published", text: published }] : []),
    ...(scorePct ? [{ label: "Quality Score", text: scorePct }] : []),
    ...(repoUrl ? [{ label: "Repository", text: repoUrl, url: repoUrl }] : []),
    ...(homeUrl && homeUrl !== repoUrl ? [{ label: "Homepage", text: homeUrl, url: homeUrl }] : []),
  ];

  const actions: Action[] = [
    { kind: "copyText", title: "Copy npm i Command", text: installCmd, icon: "copy" },
    { kind: "openUrl", title: "Open on npmjs.com", url: npmUrl, icon: "globe" },
    { kind: "copyText", title: "Copy package.json Entry", text: pkgJsonEntry, icon: "code" },
    { kind: "copyText", title: "Copy pnpm add Command", text: pnpmCmd, icon: "copy" },
    ...(repoUrl ? [{ kind: "openUrl" as const, title: "Open Repository", url: repoUrl, icon: "code" }] : []),
    { kind: "pasteText", title: "Paste Install Command", text: installCmd },
  ];

  return {
    id: `npm:${pkg.name}`,
    title: pkg.name,
    subtitle: pkg.description?.trim() || "npm package",
    accessory: formattedDl ? `${formattedDl} dl` : scorePct ?? published,
    section: "npm",
    icon: "code",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${pkg.name} \`v${pkg.version}\`\n\n${pkg.description?.trim() || "_No description provided._"}\n\n\`\`\`bash\n${installCmd}\n\`\`\`\n\n\`\`\`json\n${pkgJsonEntry}\n\`\`\`${keywords}`,
      metadata,
    },
    actions,
  };
}

export function buildCrateRow(crate: CrateResult): Row {
  const version = crate.max_stable_version || crate.newest_version || crate.max_version || "0.0.0";
  const crateUrl = `https://crates.io/crates/${encodeURIComponent(crate.name)}`;
  const docsUrl = safeHttps(crate.documentation) ?? `https://docs.rs/${encodeURIComponent(crate.name)}`;
  const repoUrl = safeHttps(crate.repository);
  const cargoAdd = `cargo add ${crate.name}`;
  const cargoToml = `${crate.name} = "${version}"`;
  const totalDl = formatDownloads(crate.downloads);
  const recentDl = crate.recent_downloads !== undefined && crate.recent_downloads !== null
    ? formatDownloads(crate.recent_downloads)
    : undefined;
  const updated = shortDate(crate.updated_at);

  const badges: RowBadge[] = [
    { text: "crates.io", tone: "orange" },
    { text: `v${version}`, tone: "accent" },
  ];

  const metadata: MetadataEntry[] = [
    { label: "Crate", text: crate.name, url: crateUrl },
    { label: "Version", text: version },
    { label: "Downloads", text: totalDl },
    ...(recentDl ? [{ label: "Recent (90 days)", text: recentDl }] : []),
    { label: "Docs", text: docsUrl, url: docsUrl },
    ...(repoUrl ? [{ label: "Repository", text: repoUrl, url: repoUrl }] : []),
    ...(updated ? [{ label: "Updated", text: updated }] : []),
  ];

  const actions: Action[] = [
    { kind: "copyText", title: "Copy cargo add Command", text: cargoAdd, icon: "copy" },
    { kind: "copyText", title: "Copy Cargo.toml Entry", text: cargoToml, icon: "code" },
    { kind: "openUrl", title: "Open on crates.io", url: crateUrl, icon: "globe" },
    { kind: "openUrl", title: "Open on docs.rs", url: docsUrl, icon: "doc" },
    ...(repoUrl ? [{ kind: "openUrl" as const, title: "Open Repository", url: repoUrl, icon: "code" }] : []),
    { kind: "pasteText", title: "Paste Cargo.toml Entry", text: cargoToml },
  ];

  return {
    id: `crate:${crate.name}`,
    title: crate.name,
    subtitle: crate.description?.trim() || "Rust crate",
    accessory: `${totalDl} dl`,
    section: "crates.io",
    icon: "code",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${crate.name} \`v${version}\`\n\n${crate.description?.trim() || "_No description provided._"}\n\n\`\`\`bash\n${cargoAdd}\n\`\`\`\n\n\`\`\`toml\n${cargoToml}\n\`\`\``,
      metadata,
    },
    actions,
  };
}
