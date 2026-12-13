// Vercel REST API client (`api.vercel.com`).

import type { QueryContext } from "#flash";
import { fetchJson, queryString } from "#flash/helpers";

export const VERCEL_SERVICE = "Vercel";
const API_BASE = "https://api.vercel.com";

export interface VercelDeployment {
  readonly uid: string;
  readonly name: string;
  readonly url?: string;
  readonly inspectorUrl?: string;
  readonly state?: string;
  readonly readyState?: string;
  readonly target?: string | null;
  readonly created?: number;
  readonly createdAt?: number;
  readonly creator?: {
    readonly username?: string;
    readonly email?: string;
  };
  readonly meta?: {
    readonly githubCommitRef?: string;
    readonly githubCommitMessage?: string;
    readonly githubCommitSha?: string;
  };
}

export interface VercelProject {
  readonly id: string;
  readonly name: string;
  readonly framework?: string | null;
  readonly nodeVersion?: string;
  readonly updatedAt?: number;
  readonly latestDeployments?: readonly VercelDeployment[];
  readonly targets?: {
    readonly production?: {
      readonly url?: string;
      readonly alias?: readonly string[];
      readonly readyState?: string;
    };
  };
  readonly link?: {
    readonly type?: string;
    readonly org?: string;
    readonly repo?: string;
  };
}

interface ProjectsResponse {
  readonly projects?: readonly VercelProject[];
}

interface DeploymentsResponse {
  readonly deployments?: readonly VercelDeployment[];
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return true;
  return err instanceof Error && err.name === "AbortError";
}

function vercelHeaders(token: string): Record<string, string> {
  return {
    Authorization: `Bearer ${token}`,
    Accept: "application/json",
  };
}

export async function listVercelProjects(
  token: string,
  teamId: string,
  search: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly VercelProject[]> {
  const qs = queryString({
    limit: 25,
    teamId: teamId.trim() || undefined,
    search: search.trim() || undefined,
  });
  const res = await fetchJson<ProjectsResponse>(
    `${API_BASE}/v9/projects${qs}`,
    ctx,
    { headers: vercelHeaders(token) },
  );
  return Array.isArray(res?.projects) ? res.projects : [];
}

export async function listVercelDeployments(
  token: string,
  teamId: string,
  projectId: string | undefined,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly VercelDeployment[]> {
  const qs = queryString({
    limit: 25,
    teamId: teamId.trim() || undefined,
    projectId: projectId?.trim() || undefined,
  });
  const res = await fetchJson<DeploymentsResponse>(
    `${API_BASE}/v6/deployments${qs}`,
    ctx,
    { headers: vercelHeaders(token) },
  );
  return Array.isArray(res?.deployments) ? res.deployments : [];
}
