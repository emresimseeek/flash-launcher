// HTTP client for `registry.npmjs.org` and `crates.io`.

import type { QueryContext } from "#flash";
import { fetchJson, queryString } from "#flash/helpers";

export const REGISTRY_SERVICE = "Package Registry";
const NPM_SEARCH_URL = "https://registry.npmjs.org/-/v1/search";
const CRATES_SEARCH_URL = "https://crates.io/api/v1/crates";

export interface NpmPackageResult {
  readonly package: {
    readonly name: string;
    readonly version: string;
    readonly description?: string;
    readonly date?: string;
    readonly keywords?: readonly string[];
    readonly publisher?: { readonly username?: string };
    readonly links?: {
      readonly npm?: string;
      readonly homepage?: string;
      readonly repository?: string;
    };
  };
  readonly downloads?: {
    readonly weekly?: number;
    readonly monthly?: number;
  };
  readonly score?: {
    readonly final?: number;
  };
}

interface NpmSearchResponse {
  readonly objects?: readonly NpmPackageResult[];
}

export interface CrateResult {
  readonly id: string;
  readonly name: string;
  readonly max_version?: string;
  readonly max_stable_version?: string | null;
  readonly newest_version?: string;
  readonly description?: string | null;
  readonly downloads?: number;
  readonly recent_downloads?: number | null;
  readonly updated_at?: string;
  readonly documentation?: string | null;
  readonly repository?: string | null;
  readonly homepage?: string | null;
}

interface CratesSearchResponse {
  readonly crates?: readonly CrateResult[];
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return true;
  return err instanceof Error && err.name === "AbortError";
}

export async function searchNpm(
  query: string,
  size: number,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly NpmPackageResult[]> {
  const qs = queryString({ text: query.trim(), size });
  const res = await fetchJson<NpmSearchResponse>(
    `${NPM_SEARCH_URL}${qs}`,
    ctx,
    { headers: { Accept: "application/json" } },
  );
  return Array.isArray(res?.objects) ? res.objects : [];
}

export async function searchCrates(
  query: string,
  perPage: number,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly CrateResult[]> {
  const qs = queryString({ q: query.trim(), per_page: perPage });
  const res = await fetchJson<CratesSearchResponse>(
    `${CRATES_SEARCH_URL}${qs}`,
    ctx,
    {
      headers: {
        Accept: "application/json",
        "User-Agent": "Flash-Launcher-Plugin/1.0 (https://flashlauncher.app)",
      },
    },
  );
  return Array.isArray(res?.crates) ? res.crates : [];
}
