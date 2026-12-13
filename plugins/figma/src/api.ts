import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError } from "#flash/helpers";

export const FIGMA_API_BASE = "https://api.figma.com/v1";
const MAX_PROJECTS_TO_EXPAND = 6;

export type FigmaEditorType = "figma" | "figjam";

export interface FigmaProject {
  readonly id: string;
  readonly name: string;
}

export interface FigmaFileSummary {
  readonly key: string;
  readonly name: string;
  readonly lastModified: string;
  readonly thumbnailUrl?: string;
  readonly editorType: FigmaEditorType;
  readonly projectId: string;
  readonly projectName: string;
}

interface RawProjectsResponse {
  readonly name?: string;
  readonly projects?: readonly { readonly id?: string; readonly name?: string }[];
}

interface RawProjectFilesResponse {
  readonly name?: string;
  readonly files?: readonly {
    readonly key?: string;
    readonly name?: string;
    readonly thumbnail_url?: string;
    readonly last_modified?: string;
    readonly editor_type?: string;
  }[];
}

interface RawSingleFileResponse {
  readonly name?: string;
  readonly lastModified?: string;
  readonly thumbnailUrl?: string;
  readonly editorType?: string;
}

export function cacheTag(token: string, teamId: string): string {
  const input = `${teamId}\0${token}`;
  let hash = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

export function extractFigmaFileKey(input: string): string | undefined {
  const trimmed = input.trim();
  const urlMatch = trimmed.match(/figma\.com\/(?:file|design|board|proto)\/([A-Za-z0-9]{10,48})/);
  if (urlMatch?.[1]) {
    return urlMatch[1];
  }
  return undefined;
}

function parseEditorType(raw: string | undefined): FigmaEditorType {
  return raw?.toLowerCase() === "figjam" ? "figjam" : "figma";
}

function permittedThumbnail(url: string | undefined): string | undefined {
  if (!url || !url.startsWith("https://")) return undefined;
  try {
    const host = new URL(url).hostname.toLowerCase();
    if (host.endsWith(".figma.com") && host !== "api.figma.com") {
      return url;
    }
  } catch {
    return undefined;
  }
  return undefined;
}

async function figmaGet<T>(
  path: string,
  token: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<T> {
  const response = await fetchWithTimeout(
    `${FIGMA_API_BASE}${path}`,
    {
      method: "GET",
      headers: {
        "X-Figma-Token": token,
        Accept: "application/json",
      },
    },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  return (await response.json()) as T;
}

export async function listTeamProjects(
  token: string,
  teamId: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<{ teamName: string; projects: FigmaProject[] }> {
  const body = await figmaGet<RawProjectsResponse>(
    `/teams/${encodeURIComponent(teamId)}/projects`,
    token,
    ctx,
  );
  const raw = Array.isArray(body?.projects) ? body.projects : [];
  const projects: FigmaProject[] = [];
  for (const proj of raw) {
    if (proj && typeof proj.id === "string" && proj.id.length > 0) {
      projects.push({
        id: proj.id,
        name: typeof proj.name === "string" && proj.name.trim() ? proj.name.trim() : `Project ${proj.id}`,
      });
    }
  }
  return {
    teamName: typeof body?.name === "string" && body.name.trim() ? body.name.trim() : `Team ${teamId}`,
    projects,
  };
}

export async function listProjectFiles(
  token: string,
  project: FigmaProject,
  ctx: Pick<QueryContext, "signal">,
): Promise<FigmaFileSummary[]> {
  const body = await figmaGet<RawProjectFilesResponse>(
    `/projects/${encodeURIComponent(project.id)}/files`,
    token,
    ctx,
  );
  const raw = Array.isArray(body?.files) ? body.files : [];
  const out: FigmaFileSummary[] = [];
  for (const file of raw) {
    if (!file || typeof file.key !== "string" || !file.key) {
      continue;
    }
    out.push({
      key: file.key,
      name: typeof file.name === "string" && file.name.trim() ? file.name.trim() : "Untitled File",
      lastModified: typeof file.last_modified === "string" ? file.last_modified : "",
      thumbnailUrl: permittedThumbnail(typeof file.thumbnail_url === "string" ? file.thumbnail_url : undefined),
      editorType: parseEditorType(file.editor_type),
      projectId: project.id,
      projectName: project.name,
    });
  }
  return out;
}

export async function listTeamFiles(
  token: string,
  teamId: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<{ teamName: string; projects: FigmaProject[]; files: FigmaFileSummary[] }> {
  const { teamName, projects } = await listTeamProjects(token, teamId, ctx);
  const slice = projects.slice(0, MAX_PROJECTS_TO_EXPAND);
  const nested = await Promise.all(slice.map((project) => listProjectFiles(token, project, ctx)));
  const files = nested.flat().sort((a, b) => b.lastModified.localeCompare(a.lastModified));
  return { teamName, projects, files };
}

export async function getFileSummaryByKey(
  token: string,
  fileKey: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<FigmaFileSummary> {
  const body = await figmaGet<RawSingleFileResponse>(
    `/files/${encodeURIComponent(fileKey)}?depth=1`,
    token,
    ctx,
  );
  return {
    key: fileKey,
    name: typeof body?.name === "string" && body.name.trim() ? body.name.trim() : fileKey,
    lastModified: typeof body?.lastModified === "string" ? body.lastModified : "",
    thumbnailUrl: permittedThumbnail(typeof body?.thumbnailUrl === "string" ? body.thumbnailUrl : undefined),
    editorType: parseEditorType(body?.editorType),
    projectId: "direct",
    projectName: "Direct Link",
  };
}
