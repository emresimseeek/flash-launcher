// Supabase Management API client (`api.supabase.com/v1`).

import type { QueryContext } from "#flash";
import { fetchJson } from "#flash/helpers";

export const SUPABASE_SERVICE = "Supabase";
const API_BASE = "https://api.supabase.com/v1";

export interface SupabaseProject {
  readonly id: string;
  readonly ref?: string;
  readonly organization_id?: string;
  readonly name: string;
  readonly region?: string;
  readonly status?: string;
  readonly created_at?: string;
  readonly database?: {
    readonly version?: string;
    readonly host?: string;
  };
}

export interface SupabaseFunction {
  readonly id: string;
  readonly slug: string;
  readonly name: string;
  readonly status?: string;
  readonly version?: number;
  readonly verify_jwt?: boolean;
  readonly created_at?: number;
  readonly updated_at?: number;
}

export interface ProjectFunctionItem {
  readonly projectRef: string;
  readonly projectName: string;
  readonly fn: SupabaseFunction;
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return true;
  return err instanceof Error && err.name === "AbortError";
}

export function projectRefOf(project: SupabaseProject): string {
  return project.ref?.trim() || project.id;
}

function supabaseHeaders(accessToken: string): Record<string, string> {
  return {
    Authorization: `Bearer ${accessToken}`,
    Accept: "application/json",
  };
}

export async function listSupabaseProjects(
  accessToken: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly SupabaseProject[]> {
  const list = await fetchJson<SupabaseProject[]>(
    `${API_BASE}/projects`,
    ctx,
    { headers: supabaseHeaders(accessToken) },
  );
  return Array.isArray(list) ? list : [];
}

export async function listProjectFunctions(
  accessToken: string,
  projectRef: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly SupabaseFunction[]> {
  const list = await fetchJson<SupabaseFunction[]>(
    `${API_BASE}/projects/${encodeURIComponent(projectRef)}/functions`,
    ctx,
    { headers: supabaseHeaders(accessToken) },
  );
  return Array.isArray(list) ? list : [];
}

export async function listAllActiveFunctions(
  accessToken: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly ProjectFunctionItem[]> {
  const projects = await listSupabaseProjects(accessToken, ctx);
  const active = projects
    .filter((p) => (p.status ?? "").toUpperCase().startsWith("ACTIVE"))
    .slice(0, 5);
  const targets = active.length > 0 ? active : projects.slice(0, 3);
  const nested = await Promise.all(
    targets.map(async (project) => {
      const ref = projectRefOf(project);
      const fns = await listProjectFunctions(accessToken, ref, ctx);
      return fns.map((fn) => ({
        projectRef: ref,
        projectName: project.name,
        fn,
      }));
    }),
  );
  return nested.flat();
}
