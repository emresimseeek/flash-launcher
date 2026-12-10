// Common translation route abstraction shared by the keyless and keyed Google Translate routes.

import type { QueryContext } from "#flash";

export interface Translation {
  readonly text: string;
  readonly detected: string;
  readonly pronunciation?: string;
  readonly correction?: string;
}

export type KeyRefusalReason = "invalid" | "apiDisabled" | "billingDisabled" | "forbidden";

export type RouteOutcome =
  | { readonly kind: "ok"; readonly translation: Translation }
  | { readonly kind: "refused" }
  | { readonly kind: "keyRefused"; readonly why: KeyRefusalReason }
  | { readonly kind: "keyLimited" }
  | { readonly kind: "unavailable" }
  | { readonly kind: "unreachable" }
  | { readonly kind: "timeout" };

export interface TranslateRoute {
  readonly routeKind: "keyless" | "keyed";
  translate(
    chunk: string,
    from: string | "auto",
    to: string,
    ctx: Pick<QueryContext, "signal" | "log">,
    deadlineMs: number,
  ): Promise<RouteOutcome>;
}
