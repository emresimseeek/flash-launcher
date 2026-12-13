// Cloudflare API v4 client (`api.cloudflare.com/client/v4`).

import type { QueryContext } from "#flash";
import { fetchJson, HttpError } from "#flash/helpers";

export const CLOUDFLARE_SERVICE = "Cloudflare";
const API_BASE = "https://api.cloudflare.com/client/v4";

interface CfEnvelope<T> {
  readonly success?: boolean;
  readonly result?: T;
  readonly errors?: ReadonlyArray<{ readonly code?: number; readonly message?: string }>;
}

export interface CfAccount {
  readonly id: string;
  readonly name: string;
}

export interface CfWorkerScript {
  readonly id: string;
  readonly etag?: string;
  readonly handlers?: readonly string[];
  readonly usage_model?: string;
  readonly compatibility_date?: string;
  readonly created_on?: string;
  readonly modified_on?: string;
  readonly script_format?: string;
}

export interface CfZone {
  readonly id: string;
  readonly name: string;
  readonly status?: string;
  readonly paused?: boolean;
  readonly plan?: { readonly name?: string };
  readonly name_servers?: readonly string[];
  readonly modified_on?: string;
  readonly account?: { readonly id?: string; readonly name?: string };
}

export interface CfDnsRecord {
  readonly id: string;
  readonly type: string;
  readonly name: string;
  readonly content: string;
  readonly proxied?: boolean;
  readonly ttl?: number;
  readonly comment?: string | null;
  readonly modified_on?: string;
}

export interface CfPagesDeployment {
  readonly id?: string;
  readonly url?: string;
  readonly environment?: string;
  readonly created_on?: string;
  readonly latest_stage?: {
    readonly name?: string;
    readonly status?: string;
  };
  readonly deployment_trigger?: {
    readonly metadata?: {
      readonly branch?: string;
      readonly commit_hash?: string;
      readonly commit_message?: string;
    };
  };
}

export interface CfPagesProject {
  readonly id?: string;
  readonly name: string;
  readonly subdomain?: string;
  readonly domains?: readonly string[];
  readonly production_branch?: string;
  readonly created_on?: string;
  readonly latest_deployment?: CfPagesDeployment | null;
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return true;
  return err instanceof Error && err.name === "AbortError";
}

async function cfGet<T>(
  apiToken: string,
  path: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<T> {
  const res = await fetchJson<CfEnvelope<T>>(`${API_BASE}${path}`, ctx, {
    headers: {
      Authorization: `Bearer ${apiToken}`,
      Accept: "application/json",
    },
  });
  if (res.success === false) {
    const msg = res.errors?.[0]?.message ?? "Cloudflare API error";
    throw new HttpError(400, msg);
  }
  return res.result as T;
}

export async function resolveAccountId(
  apiToken: string,
  configuredAccountId: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<string> {
  const clean = configuredAccountId.trim();
  if (clean.length > 0) return clean;
  const accounts = await cfGet<readonly CfAccount[]>(apiToken, "/accounts?per_page=5", ctx);
  const first = Array.isArray(accounts) ? accounts[0]?.id : undefined;
  if (!first) {
    throw new HttpError(404, "No Cloudflare account found; set Account ID in settings");
  }
  return first;
}

export async function listWorkers(
  apiToken: string,
  accountId: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly CfWorkerScript[]> {
  const list = await cfGet<readonly CfWorkerScript[]>(
    apiToken,
    `/accounts/${encodeURIComponent(accountId)}/workers/scripts`,
    ctx,
  );
  return Array.isArray(list) ? list : [];
}

export async function listZones(
  apiToken: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly CfZone[]> {
  const list = await cfGet<readonly CfZone[]>(apiToken, "/zones?per_page=25", ctx);
  return Array.isArray(list) ? list : [];
}

export async function listDnsRecords(
  apiToken: string,
  zoneId: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly CfDnsRecord[]> {
  const list = await cfGet<readonly CfDnsRecord[]>(
    apiToken,
    `/zones/${encodeURIComponent(zoneId)}/dns_records?per_page=50`,
    ctx,
  );
  return Array.isArray(list) ? list : [];
}

export async function listPagesProjects(
  apiToken: string,
  accountId: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly CfPagesProject[]> {
  const list = await cfGet<readonly CfPagesProject[]>(
    apiToken,
    `/accounts/${encodeURIComponent(accountId)}/pages/projects`,
    ctx,
  );
  return Array.isArray(list) ? list : [];
}
