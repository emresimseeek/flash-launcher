# Helpers (`#flash/helpers`)

`#flash/helpers` is a small, runtime-neutral helper module vendored into `flash/helpers.mts` by
`flash sdk`. It uses only standard Web APIs (`fetch`, `AbortController`, `AbortSignal`, timers).

## First-party timing and cache defaults

- `TYPING_PAUSE_MS` (`350`): pause after typing stops before firing remote searches/translations.
- `SUGGEST_PAUSE_MS` (`150`): shorter pause for live autocomplete suggestions.
- `SEARCH_MIN_CHARS` (`2`): minimum trimmed length before sending remote searches.
- `SEARCH_MEMO_MS` (`60_000`) / `LIST_MEMO_MS` (`60_000`): one-minute in-RAM memo TTLs.
- `WRITE_TIMEOUT_MS` (`15_000`): timeout for write actions matching the sandbox HTTP total limit.

## `fetchWithTimeout(url, init, ctx, timeoutMs?)` and `fetchJson(url, ctx, options?)`

```ts
import { fetchJson, fetchWithTimeout, HttpError } from "#flash/helpers";

const raw = await fetchWithTimeout("https://api.example.test/post", { method: "POST" }, ctx, 8000);
const data = await fetchJson<{ items: string[] }>("https://api.example.test/search", ctx, {
  timeoutMs: 8000,
  headers: { Accept: "application/json" },
});
```

- `fetchWithTimeout` combines `ctx.signal`, any `init.signal`, and a `timeoutMs` timer (`TimeoutError`), clears its timer on settle, and returns the `Response` regardless of status.
- `fetchJson` wraps `fetchWithTimeout`, throwing `HttpError` (with `.status`) on non-2xx responses.
- `signedInFetch(ctx, url, init?, options?)` attaches `Authorization: Bearer <accessToken>` from `ctx.auth.token()`, retries once with `ctx.auth.token({ refresh: true })` when `isAuthFailure` (default `res.status === 401`) fires and `retryOnAuthFailure !== false`, and throws `SignInRequiredError` on a repeated auth failure or when `ctx.auth.token()` asks for sign-in. Pass `pasted: { token, header }` when a plugin also supports a pasted token fallback; the call returns `{ response, credential }`, falling back to the pasted token only on `SignInRequiredError`.
- `credentialKind(ctx, pastedToken?)` inspects the active credential (`"signIn"`, `"token"`, or `"none"`) without returning secrets and increments a monotonic in-RAM `epoch` whenever the credential changes; `currentCredentialEpoch()` reads the current epoch without calling `ctx.auth.token()`.
- `foldForMatch(text)` folds case, combining marks, and Turkish/European special letters (`ı`, `İ`, `ğ`, `ş`, `ç`, `ö`, `ü`, `ß`) for matching without `Intl`.

## `waitForTypingPause(ctx, ms?)`

Resolves after `ms` (default `TYPING_PAUSE_MS = 350`). If `ctx.signal` aborts first, clears the
timer immediately and rejects with an `AbortError`.

## `markdownFromPlainText(text)`

Converts plain text into CommonMark that renders the exact literal text by backslash-escaping all
ASCII punctuation, turning intra-paragraph newlines into backslash hard breaks, and preserving
blank-line paragraph breaks.

## `queryString(params)`, `retryAfterMs(response, nowMs?)`, and `RequestBudget(count, windowMs)`

- `queryString(params)`: builds deterministic `?k=v&...` strings via `encodeURIComponent`, repeating array keys and skipping `undefined`.
- `retryAfterMs(response, nowMs?)`: reads `Retry-After` delta-seconds or HTTP-date into milliseconds.
- `RequestBudget(count, windowMs)`: rolling in-RAM rate budget whose `.take(nowMs?)` returns `{ ok: true }` or `{ ok: false, readyAtMs }`.

## `failureOf(errOrRes, nowMs?)`, `failureRow(service, failure, nowMs?, credential?)`, `errorRow(error, id?)`, `isRetry(act)`

- `failureOf` and `failureRow` map HTTP status classes, timeouts, sign-in errors (`SignInRequiredError`), and network failures into a consistent row table with **Open Settings** and **Retry** (`id: "retry"`) actions. Pass `credential = "signIn"` for OAuth plugins so 401/sign-in errors prompt `"Sign in to <Service> again"`, or `"none"` when neither sign-in nor a pasted token is configured.
- `errorRow` builds a quick single error row titled with the error message (cut to 200 characters).
- `isRetry` checks whether a `run` action has `id === "retry"`.

## `readSuggestions(body)` and `linkActions(url, title?, opensIn?)`

- `readSuggestions(body)`: parses OpenSearch Suggestions 1.1 tuples, trims, drops empty entries, caps at 10, and throws `SuggestionShapeError` on invalid shapes.
- `linkActions(url, title?, opensIn?)`: returns primary `openUrl` (panel or browser), alternate `openUrl`, and **Copy URL** (`copyText`).

## `memo(ttlMs, load)`

In-memory TTL cache keyed by string, holding up to 256 entries (oldest evicted first), with `.clear()` to drop cached entries in place. Rejections
are never cached.

```ts
import { memo } from "#flash/helpers";

const cachedFetch = memo(30_000, async (q) => loadResults(q));
```
