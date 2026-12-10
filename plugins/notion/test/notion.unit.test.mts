import assert from "node:assert/strict";
import { mock, test } from "node:test";

import type { QueryAnswer, Row } from "#flash";
import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";

import { createNotionPlugin as createRawNotionPlugin } from "../main.ts";

function unwrapRows(ans: QueryAnswer): Row[] {
  return Array.isArray(ans) ? ans : ans.rows;
}

function createNotionPlugin() {
  const raw = createRawNotionPlugin();
  return {
    ...raw,
    async query(text: string, ctx: Parameters<typeof raw.query>[1]): Promise<Row[]> {
      return unwrapRows(await raw.query(text, ctx));
    },
  };
}
import { pageIdFrom } from "../src/client.ts";
import { NOTION_API_BASE, NOTION_VERSION, PREVIEW_MARKDOWN_BYTES } from "../src/limits.ts";
import {
  commonMarkFromNotion,
  notionMarkdownFrom,
  truncatePreviewMarkdown,
  utf8ByteLength,
} from "../src/markdown.ts";
import { NotionState } from "../src/state.ts";

const TEST_TOKEN = "test-token-not-real";

function pastedCtx(overrides: Parameters<typeof fakeContext>[0] = {}) {
  return fakeContext({ auth: "signInRequired", ...overrides });
}

async function flushMicrotasks(): Promise<void> {
  for (let i = 0; i < 12; i += 1) {
    await Promise.resolve();
  }
}

function notionPage(overrides: Record<string, unknown> = {}) {
  return {
    object: "page",
    id: "a1b2c3d4-e5f6-7890-abcd-ef1234567890",
    url: "https://app.notion.com/p/a1b2c3d4e5f67890abcdef1234567890",
    icon: { type: "emoji", emoji: "🗺️" },
    properties: {
      title: {
        id: "title",
        type: "title",
        title: [{ plain_text: "Product Roadmap" }],
      },
    },
    ...overrides,
  };
}

function notionEntry(
  method: "GET" | "POST",
  pathAndQuery: string,
  bodyObj: unknown,
  status = 200,
  headers?: Record<string, string>,
) {
  return {
    method,
    url: `${NOTION_API_BASE}${pathAndQuery}`,
    status,
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(bodyObj),
  };
}

test("version_header_on_every_request, recent_sorts_by_last_edited, rows_join_emoji_and_title, untitled_when_empty", async () => {
  const plugin = createNotionPlugin();
  plugin.start({ token: TEST_TOKEN });
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", {
      results: [
        notionPage(),
        notionPage({
          id: "b2c3d4e5-f6a7-8901-bcde-f12345678901",
          url: "https://www.notion.so/Untitled-b2c3d4e5f6a78901bcdef12345678901",
          icon: null,
          properties: {
            Name: { id: "title", type: "title", title: [] },
          },
        }),
        {
          object: "data_source",
          id: "c3d4e5f6-a7b8-9012-cdef-123456789012",
          url: "https://app.notion.com/ds/c3d4e5f6a7b89012cdef123456789012",
          icon: { type: "emoji", emoji: "📚" },
          title: [{ plain_text: "Docs Index" }],
        },
      ],
    }),
  ]);
  const ctx = pastedCtx();
  try {
    const rows = await plugin.query("", ctx);
    assert.equal(stub.requests.length, 1);
    const req = stub.requests[0]!;
    assert.equal(req.headers["authorization"], `Bearer ${TEST_TOKEN}`);
    assert.equal(req.headers["notion-version"], NOTION_VERSION);
    assert.equal(req.url.includes(TEST_TOKEN), false);
    assert.equal(req.body.includes(TEST_TOKEN), false);
    assert.deepEqual(JSON.parse(req.body), {
      sort: { timestamp: "last_edited_time", direction: "descending" },
      page_size: 20,
    });

    assert.equal(rows[0]!.title, "New Page…");
    assert.equal(rows[1]!.id, "page:a1b2c3d4-e5f6-7890-abcd-ef1234567890");
    assert.equal(rows[1]!.title, "🗺️ Product Roadmap");
    assert.equal(rows[1]!.subtitle, "Page");
    assert.deepEqual(
      rows[1]!.actions?.map((a) => a.title),
      ["Open in Notion", "Copy Link", "Preview", "Copy Title"],
    );
    assert.equal(rows[2]!.title, "Untitled");
    assert.equal(rows[3]!.id, "source:c3d4e5f6-a7b8-9012-cdef-123456789012");
    assert.equal(rows[3]!.title, "📚 Docs Index");
    assert.equal(rows[3]!.subtitle, "Database");
    assert.deepEqual(
      rows[3]!.actions?.map((a) => a.title),
      ["Open in Notion", "Copy Link"],
    );
  } finally {
    stub.restore();
  }
});

test("search_asks_title_only after typing pause", async () => {
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  const plugin = createNotionPlugin();
  plugin.start({ token: TEST_TOKEN });
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", {
      results: [notionPage()],
    }),
  ]);
  const ctx = pastedCtx();
  try {
    const pending = plugin.query("roadmap", ctx);
    await flushMicrotasks();
    mock.timers.tick(TYPING_PAUSE_MS);
    const rows = await pending;
    assert.equal(stub.requests.length, 1);
    assert.equal(stub.requests[0]!.url, `${NOTION_API_BASE}/search?filter_properties=title`);
    assert.equal(stub.requests[0]!.headers["notion-version"], NOTION_VERSION);
    assert.deepEqual(JSON.parse(stub.requests[0]!.body), {
      query: "roadmap",
      page_size: 20,
    });
    assert.equal(rows[0]!.title, "🗺️ Product Roadmap");
    assert.equal(rows[1]!.title, "New Page “roadmap”");
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});

test("capture_with_parent_sends_page_id, capture_personal_token_sends_no_parent, capture_internal_token_without_parent_opens_settings", async () => {
  // 1. With configured parent link: sends parent.page_id directly without calling /users/me.
  const withParent = createNotionPlugin();
  withParent.start({
    token: TEST_TOKEN,
    parent: "https://www.notion.so/Home-a1b2c3d4e5f67890abcdef1234567890?pvs=4",
  });
  const stubParent = stubFetch([
    notionEntry("POST", "/pages", notionPage()),
  ]);
  const ctx1 = pastedCtx();
  try {
    const res = await withParent.action(
      { id: "cmd:new-page-query" },
      { id: "capture", data: { title: "Roadmap idea" } },
      ctx1,
    );
    assert.deepEqual(res, { then: { kind: "setQuery", text: "" }, message: "Page created" });
    assert.equal(stubParent.requests.length, 1);
    const sent = JSON.parse(stubParent.requests[0]!.body) as {
      parent?: { page_id: string };
      properties: { title: { title: Array<{ text: { content: string } }> } };
    };
    assert.deepEqual(sent.parent, { page_id: "a1b2c3d4-e5f6-7890-abcd-ef1234567890" });
    assert.equal(sent.properties.title.title[0]!.text.content, "Roadmap idea");
  } finally {
    stubParent.restore();
  }

  // 2. Personal token without parent: checks /users/me once, omits parent.
  const personal = createNotionPlugin();
  personal.start({ token: TEST_TOKEN, parent: "" });
  const stubPersonal = stubFetch([
    notionEntry("GET", "/users/me", { bot: { owner: { type: "user" } } }),
    notionEntry("POST", "/pages", notionPage({ parent: { type: "workspace", workspace: true } })),
    notionEntry("POST", "/pages", notionPage({ parent: { type: "workspace", workspace: true } })),
  ]);
  try {
    const r1 = await personal.action(
      { id: "cmd:new-page-query" },
      { id: "capture", data: { title: "Private 1" } },
      pastedCtx(),
    );
    assert.deepEqual(r1, { then: { kind: "setQuery", text: "" }, message: "Page created" });
    const firstCreateBody = JSON.parse(stubPersonal.requests[1]!.body) as Record<string, unknown>;
    assert.equal("parent" in firstCreateBody, false);

    // Second capture reuses cached token kind without repeating /users/me.
    await personal.action(
      { id: "cmd:new-page-query" },
      { id: "capture", data: { title: "Private 2" } },
      pastedCtx(),
    );
    assert.equal(stubPersonal.requests.length, 3);
  } finally {
    stubPersonal.restore();
  }

  // 3. Internal workspace token without parent: refuses to create and opens settings.
  const internal = createNotionPlugin();
  internal.start({ token: TEST_TOKEN, parent: "" });
  const stubInternal = stubFetch([
    notionEntry("GET", "/users/me", { bot: { owner: { type: "workspace" } } }),
    notionEntry("POST", "/search?filter_properties=title", { results: [] }),
  ]);
  try {
    const r = await internal.action(
      { id: "cmd:new-page-query" },
      { id: "capture", data: { title: "Blocked" } },
      pastedCtx(),
    );
    assert.deepEqual(r, {
      then: { kind: "openSettings" },
      message: "Set a page for new pages first",
    });
    assert.equal(stubInternal.requests.length, 1);

    const emptyRows = await internal.query("", pastedCtx());
    assert.equal(emptyRows[0]!.title, "Set a page for new pages");
    assert.equal(emptyRows[0]!.actions?.[0]?.kind, "openSettings");
  } finally {
    stubInternal.restore();
  }
});

test("page_id_from_link_uuid_and_hex and page_id_refuses_other_text", () => {
  const expected = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
  assert.equal(pageIdFrom("a1b2c3d4e5f67890abcdef1234567890"), expected);
  assert.equal(pageIdFrom("A1B2C3D4-E5F6-7890-ABCD-EF1234567890"), expected);
  assert.equal(pageIdFrom(`https://www.notion.so/Title-${"a1b2c3d4e5f67890abcdef1234567890"}`), expected);
  assert.equal(pageIdFrom(`https://app.notion.com/p/${expected}#block`), expected);
  assert.equal(pageIdFrom("   "), undefined);
  assert.equal(pageIdFrom("not-a-valid-page-id"), undefined);
  assert.equal(pageIdFrom("https://notion.so/short-id"), undefined);
});

test("markdown_tags_become_links_or_text, markdown_code_fences_untouched, and preview truncation", () => {
  const sample = [
    "# Heading",
    "",
    'See <mention url="https://app.notion.com/p/123">Alice</mention> and <mention url="user://u1">Bob</mention>.',
    'Open <page url="https://app.notion.com/p/456">Design Doc</page> and <database url="https://app.notion.com/ds/789" inline="true">Tasks</database>.',
    'Block <unknown url="https://app.notion.com/p/999" alt="Synced block"/> and <unknown url="notion://x" alt="Other"/>.',
    '<image source="https://files.notion.so/img.png">Architecture diagram</image>',
    '<callout icon="💡" color="yellow_bg">Callout body</callout>',
    "<toggle>Toggle title\nNested text</toggle>",
    "Literal escaped \\<mention url=\"https://x\">keep\\</mention> and inline `<page url=\"https://x\">code</page>`.",
    "",
    "```xml",
    '<mention url="https://app.notion.com/p/123">Keep raw in fence</mention>',
    "<callout>Inside fence</callout>",
    "```",
  ].join("\n");

  const out = commonMarkFromNotion(sample);
  assert.ok(out.includes("[Alice](https://app.notion.com/p/123) and Bob."));
  assert.ok(out.includes("[Design Doc](https://app.notion.com/p/456) and [Tasks](https://app.notion.com/ds/789)."));
  assert.ok(out.includes("[Synced block](https://app.notion.com/p/999) and Other."));
  assert.ok(out.includes("Architecture diagram"));
  assert.equal(out.includes("files.notion.so"), false);
  assert.ok(out.includes("Callout body"));
  assert.ok(out.includes("Toggle title\nNested text"));
  assert.ok(out.includes("\\<mention"));
  assert.ok(out.includes('`<page url="https://x">code</page>`'));
  assert.ok(out.includes('<mention url="https://app.notion.com/p/123">Keep raw in fence</mention>'));
  assert.ok(out.includes("<callout>Inside fence</callout>"));

  // Byte-cap line-boundary truncation & server truncated flag.
  const line = "a".repeat(1000);
  const huge = Array.from({ length: 300 }, () => line).join("\n");
  const cut = truncatePreviewMarkdown(huge, false);
  assert.ok(utf8ByteLength(cut) <= PREVIEW_MARKDOWN_BYTES);
  assert.ok(cut.endsWith("\n\nOpen the page in Notion to read the rest"));
  const bodyBeforeNotice = cut.slice(0, cut.indexOf("\n\nOpen the page"));
  assert.equal(bodyBeforeNotice.split("\n").every((l) => l === line), true);

  const serverCut = truncatePreviewMarkdown("Short body", true);
  assert.equal(serverCut, "Short body\n\nOpen the page in Notion to read the rest");
});

test("form_content_escapes_tags outside fenced code blocks", () => {
  const input = [
    "Paragraph with <callout>tag</callout> and < and already \\<escaped>.",
    "```html",
    "<div class=\"keep\">inside fence</div>",
    "```",
    "After <mention>",
  ].join("\n");
  assert.equal(
    notionMarkdownFrom(input),
    [
      "Paragraph with \\<callout>tag\\</callout> and \\< and already \\<escaped>.",
      "```html",
      "<div class=\"keep\">inside fence</div>",
      "```",
      "After \\<mention>",
    ].join("\n"),
  );
});

test("blocked_429_is_no_access_not_wait, failure_rows_for_each_status, memos reset on write/token change, and views gating", async () => {
  const plugin = createNotionPlugin();
  plugin.start({ token: TEST_TOKEN, parent: "a1b2c3d4e5f67890abcdef1234567890" });
  const stub = stubFetch([
    notionEntry(
      "POST",
      "/search?filter_properties=title",
      {
        code: "rate_limited",
        additional_data: { rate_limit_reason: "public_api_request_blocked" },
      },
      429,
      { "retry-after": "30" },
    ),
    notionEntry("GET", "/pages/p1/markdown?markdown_version=v2", { code: "restricted_resource" }, 403),
    notionEntry("POST", "/search?filter_properties=title", { code: "unauthorized" }, 401),
    notionEntry("POST", "/search?filter_properties=title", {}, 529),
    notionEntry("POST", "/search?filter_properties=title", { results: [notionPage()] }),
    notionEntry("POST", "/pages", notionPage({ id: "p-new", url: "https://app.notion.com/p/new" })),
    notionEntry("POST", "/search?filter_properties=title", { results: [notionPage()] }),
  ]);
  const ctx = pastedCtx();
  try {
    const blocked = await plugin.query("", ctx);
    assert.equal(blocked[1]!.title, "No access in Notion");
    assert.equal(blocked[1]!.subtitle, "Retrying won't help");

    const previewErr = await plugin.action(
      { id: "page:p1" },
      { id: "preview", data: { id: "p1", title: "Secret", url: "https://app.notion.com/p/p1" } },
      ctx,
    );
    assert.equal(previewErr.message, "No access in Notion");

    const unauth = await plugin.query("", ctx);
    assert.equal(unauth[1]!.title, "Notion refused the token");

    const unavailable = await plugin.query("", ctx);
    assert.equal(unavailable[1]!.title, "Notion is not answering");

    // Recent loads into memo, then form submit clears memo so next query("") hits network again.
    await plugin.query("", ctx);
    assert.equal(stub.requests.length, 5);
    await plugin.query("", ctx);
    assert.equal(stub.requests.length, 5);

    const submitted = await plugin.submit(
      { id: "new-page" },
      { title: "Spec Page", content: "Body <tag>" },
      ctx,
    );
    assert.equal(submitted.message, "Page created");
    assert.equal(submitted.then?.kind, "replace");
    const postBody = JSON.parse(stub.requests[5]!.body) as { markdown?: string; markdown_version?: string };
    assert.equal(postBody.markdown, "Body \\<tag>");
    assert.equal(postBody.markdown_version, "v2");

    await plugin.query("", ctx);
    assert.equal(stub.requests.length, 7);

    // Token change drops memo and views=[] hides Preview & New Page...
    plugin.settingsChanged({ token: "new-token" });
    const stub2 = stubFetch([
      notionEntry("POST", "/search?filter_properties=title", { results: [notionPage()] }),
    ]);
    try {
      const noViews = await plugin.query("", pastedCtx({ views: [] }));
      assert.equal(noViews.some((r) => r.id === "cmd:new-page"), false);
      assert.equal(noViews[0]!.actions?.some((a) => a.title === "Preview"), false);
    } finally {
      stub2.restore();
    }
  } finally {
    stub.restore();
  }
});

test("commonMarkFromNotion preserves URI autolinks with trailing slash", () => {
  const input = [
    "Visit <https://example.com/> and <https://example.com/docs/v2/> for details.",
    "Also keep `<https://inline.example.com/>` and strip <p/>.",
  ].join("\n");
  assert.equal(
    commonMarkFromNotion(input),
    [
      "Visit <https://example.com/> and <https://example.com/docs/v2/> for details.",
      "Also keep `<https://inline.example.com/>` and strip .",
    ].join("\n"),
  );
});

test("notionMarkdownFrom preserves angle brackets inside inline code spans", () => {
  const input = [
    "Type `Array<string>` and ``Map<string, `k`>`` stays verbatim, while a < b escapes.",
    "Unclosed `code < angle still escapes.",
  ].join("\n");
  assert.equal(
    notionMarkdownFrom(input),
    [
      "Type `Array<string>` and ``Map<string, `k`>`` stays verbatim, while a \\< b escapes.",
      "Unclosed `code \\< angle still escapes.",
    ].join("\n"),
  );
});

test("form submit validates whitespace-only title locally without calling Notion", async () => {
  const plugin = createNotionPlugin();
  plugin.start({ token: TEST_TOKEN });
  const stub = stubFetch([]);
  const ctx = pastedCtx();
  try {
    const res = await plugin.submit({ id: "new-page" }, { title: "   \t\n  ", content: "Body" }, ctx);
    assert.deepEqual(res, { errors: { title: "Enter a title" } });
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("sign_in_primary_sends_bearer_token_and_uses_signIn_auth_wording", async () => {
  const plugin = createNotionPlugin();
  plugin.start({});
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", { results: [notionPage()] }),
    notionEntry("GET", "/pages/page-one/markdown?markdown_version=v2", { code: "restricted_resource" }, 403),
    notionEntry("POST", "/search?filter_properties=title", { code: "restricted_resource" }, 403),
    notionEntry("POST", "/search?filter_properties=title", { code: "unauthorized" }, 401),
  ]);
  const ctx = fakeContext({ auth: { accessToken: "test-token-not-real-oauth", scopes: [] } });
  try {
    const recent = await plugin.query("", ctx);
    assert.equal(recent[1]!.title, "🗺️ Product Roadmap");
    assert.equal(stub.requests[0]!.headers["authorization"], "Bearer test-token-not-real-oauth");

    const previewErr = await plugin.action(
      { id: "page:page-one" },
      { id: "preview", data: { id: "page-one", title: "Secret", url: "https://app.notion.com/p/page-one" } },
      ctx,
    );
    assert.equal(previewErr.message, "No access in Notion");

    mock.timers.enable({ apis: ["setTimeout", "Date"] });
    try {
      const pendingForbidden = plugin.query("alpha", fakeContext({
        auth: { accessToken: "test-token-not-real-oauth-2", scopes: [] },
      }));
      await flushMicrotasks();
      mock.timers.tick(TYPING_PAUSE_MS);
      const searchForbidden = await pendingForbidden;
      const forbiddenRow = searchForbidden.find((r) => r.id === "error");
      assert.equal(forbiddenRow?.title, "No access in Notion");
      assert.equal(forbiddenRow?.subtitle, "Check which pages are shared with Flash");

      // 401 on sign-in with failing forced refresh yields "Sign in to Notion again".
      const unauthCtx = fakeContext({
        auth: [
          { accessToken: "test-token-not-real-oauth-2", scopes: [] },
          { accessToken: "test-token-not-real-oauth-2", scopes: [] },
          "signInRequired",
        ],
      });
      const pendingUnauth = plugin.query("beta", unauthCtx);
      await flushMicrotasks();
      mock.timers.tick(TYPING_PAUSE_MS);
      const unauth = await pendingUnauth;
      const errRow = unauth.find((r) => r.id === "error");
      assert.equal(errRow?.title, "Sign in to Notion again");
      assert.deepEqual(unauthCtx.authCalls, [
        { refresh: false },
        { refresh: false },
        { refresh: true },
      ]);
    } finally {
      mock.timers.reset();
    }
  } finally {
    stub.restore();
  }
});

test("sign_in_401_triggers_single_forced_refresh", async () => {
  const plugin = createNotionPlugin();
  plugin.start({ token: "test-token-not-real-pasted" });
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", { code: "unauthorized" }, 401),
    notionEntry("POST", "/search?filter_properties=title", { results: [notionPage()] }),
  ]);
  const stale = { accessToken: "test-token-not-real-stale", scopes: [] };
  const fresh = { accessToken: "test-token-not-real-fresh", scopes: [] };
  const ctx = fakeContext({ auth: [stale, stale, fresh] });
  try {
    const rows = await plugin.query("", ctx);
    assert.equal(rows[1]!.title, "🗺️ Product Roadmap");
    assert.equal(stub.requests.length, 2);
    assert.equal(stub.requests[0]!.headers["authorization"], "Bearer test-token-not-real-stale");
    assert.equal(stub.requests[1]!.headers["authorization"], "Bearer test-token-not-real-fresh");
    assert.deepEqual(ctx.authCalls, [
      { refresh: false },
      { refresh: false },
      { refresh: true },
    ]);
  } finally {
    stub.restore();
  }
});

test("sign_in_expired_falls_back_to_pasted_on_reads_but_does_not_retry_create", async () => {
  const plugin = createNotionPlugin();
  plugin.start({
    token: "test-token-not-real-pasted",
    parent: "a1b2c3d4e5f67890abcdef1234567890",
  });
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", { code: "unauthorized" }, 401),
    notionEntry("POST", "/search?filter_properties=title", { results: [notionPage()] }),
    notionEntry("POST", "/pages", { code: "unauthorized" }, 401),
  ]);
  const stale = { accessToken: "test-token-not-real-stale", scopes: [] };
  const readCtx = fakeContext({ auth: [stale, stale, "signInRequired"] });
  const writeCtx = fakeContext({ auth: [stale, stale] });
  try {
    const rows = await plugin.query("", readCtx);
    assert.equal(rows[1]!.title, "🗺️ Product Roadmap");
    assert.equal(stub.requests.length, 2);
    assert.equal(stub.requests[0]!.headers["authorization"], "Bearer test-token-not-real-stale");
    assert.equal(stub.requests[1]!.headers["authorization"], "Bearer test-token-not-real-pasted");

    // Non-idempotent page creation passes retryOnAuthFailure: false so 401 does NOT retry.
    const created = await plugin.action(
      { id: "cmd:new-page-query" },
      { id: "capture", data: { title: "Do Not Duplicate" } },
      writeCtx,
    );
    assert.equal(created.message, "Sign in to Notion again");
    assert.equal(stub.requests.length, 3);
    assert.equal(stub.requests[2]!.headers["authorization"], "Bearer test-token-not-real-stale");
    assert.deepEqual(writeCtx.authCalls, [{ refresh: false }, { refresh: false }]);
  } finally {
    stub.restore();
  }
});

test("neither_credential_returns_single_setup_row_with_zero_requests", async () => {
  const plugin = createNotionPlugin();
  plugin.start({});
  const stub = stubFetch([]);
  const ctx = pastedCtx();
  try {
    for (const q of ["", "a", "roadmap"]) {
      const rows = await plugin.query(q, ctx);
      assert.deepEqual(rows, [
        {
          id: "error",
          title: "Sign in to Notion",
          subtitle: "Or paste a token in settings",
          actions: [{ kind: "openSettings", title: "Open Settings" }],
        },
      ]);
    }
    const actRes = await plugin.action({ id: "cmd:new-page" }, { id: "newPage" }, ctx);
    assert.deepEqual(actRes, { then: { kind: "openSettings" }, message: "Sign in to Notion" });

    const submitRes = await plugin.submit({ id: "new-page" }, { title: "Draft", content: "" }, ctx);
    assert.deepEqual(submitRes, { errors: { _form: "Sign in to Notion" } });

    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("credential_epoch_rotation_clears_ram_memos_without_settings_change", async () => {
  const plugin = createNotionPlugin();
  plugin.start({ token: "test-token-not-real-pasted" });
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", {
      results: [notionPage({ properties: { title: { id: "title", type: "title", title: [{ plain_text: "Account Alpha" }] } } })],
    }),
    notionEntry("POST", "/search?filter_properties=title", {
      results: [notionPage({ properties: { title: { id: "title", type: "title", title: [{ plain_text: "Account Beta" }] } } })],
    }),
    notionEntry("POST", "/search?filter_properties=title", {
      results: [notionPage({ properties: { title: { id: "title", type: "title", title: [{ plain_text: "Pasted Fallback" }] } } })],
    }),
  ]);
  const alphaCtx = fakeContext({ auth: { accessToken: "test-token-not-real-alpha", scopes: [] } });
  const betaCtx = fakeContext({ auth: { accessToken: "test-token-not-real-beta", scopes: [] } });
  try {
    const rAlpha = await plugin.query("", alphaCtx);
    assert.equal(rAlpha[1]!.title, "🗺️ Account Alpha");
    // Same account stays memoized.
    const rAlphaAgain = await plugin.query("", alphaCtx);
    assert.equal(rAlphaAgain[1]!.title, "🗺️ Account Alpha");
    assert.equal(stub.requests.length, 1);

    // Account switch drops memo automatically.
    const rBeta = await plugin.query("", betaCtx);
    assert.equal(rBeta[1]!.title, "🗺️ Account Beta");
    assert.equal(stub.requests.length, 2);

    // Signing out and falling back to pasted token drops memo automatically.
    const rPasted = await plugin.query("", pastedCtx());
    assert.equal(rPasted[1]!.title, "🗺️ Pasted Fallback");
    assert.equal(stub.requests.length, 3);
  } finally {
    stub.restore();
  }
});

test("new_page_without_parent_under_sign_in_asks_no_users_me and empty_search_names_shared_pages", async () => {
  const plugin = createNotionPlugin();
  plugin.start({ parent: "" });
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", { results: [] }),
    notionEntry("POST", "/search?filter_properties=title", { results: [] }),
    notionEntry("POST", "/pages", notionPage({ parent: { type: "workspace", workspace: true } })),
  ]);
  const ctx = fakeContext({ auth: { accessToken: "test-token-not-real-oauth", scopes: [] } });
  try {
    const emptyRows = await plugin.query("", ctx);
    assert.equal(emptyRows[0]!.title, "New Page…");
    assert.equal(emptyRows[1]!.id, "empty");
    assert.equal(emptyRows[1]!.title, "No pages found");
    assert.equal(emptyRows[1]!.subtitle, "Flash sees only the pages you shared when you signed in");

    mock.timers.enable({ apis: ["setTimeout", "Date"] });
    try {
      const pending = plugin.query("unshared", ctx);
      await flushMicrotasks();
      mock.timers.tick(TYPING_PAUSE_MS);
      const searchRows = await pending;
      assert.equal(searchRows[0]!.id, "empty");
      assert.equal(searchRows[0]!.subtitle, "Flash sees only the pages you shared when you signed in");
      assert.equal(searchRows[1]!.title, "New Page “unshared”");
    } finally {
      mock.timers.reset();
    }

    const openForm = await plugin.action({ id: "cmd:new-page" }, { id: "newPage" }, ctx);
    assert.equal(openForm.then?.kind, "push");
    assert.equal(stub.requests.length, 2);

    const created = await plugin.action(
      { id: "cmd:new-page-query" },
      { id: "capture", data: { title: "Workspace Private" } },
      ctx,
    );
    assert.deepEqual(created, { then: { kind: "setQuery", text: "" }, message: "Page created" });
    assert.equal(stub.requests.length, 3);
    assert.equal(stub.requests.some((r) => r.url.includes("/users/me")), false);
    const body = JSON.parse(stub.requests[2]!.body) as Record<string, unknown>;
    assert.equal("parent" in body, false);
  } finally {
    stub.restore();
  }
});

test("expired_oauth_fallback_to_pasted_empty_results_omits_shared_pages_message", async () => {
  const plugin = createNotionPlugin();
  plugin.start({ token: "test-token-not-real-pasted" });
  const stale = { accessToken: "test-token-not-real-stale", scopes: [] };
  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", { code: "unauthorized" }, 401),
    notionEntry("POST", "/search?filter_properties=title", { results: [] }),
    notionEntry("POST", "/search?filter_properties=title", { code: "unauthorized" }, 401),
    notionEntry("POST", "/search?filter_properties=title", { results: [] }),
  ]);

  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  try {
    const emptyCtx = fakeContext({ auth: [stale, stale, "signInRequired"] });
    const recentRows = await plugin.query("", emptyCtx);
    assert.deepEqual(
      recentRows.map((r) => r.id),
      ["cmd:new-page"],
    );
    assert.equal(
      recentRows.some((r) => r.subtitle === "Flash sees only the pages you shared when you signed in"),
      false,
    );

    const searchCtx = fakeContext({ auth: [stale, stale, "signInRequired"] });
    const pendingSearch = plugin.query("unshared", searchCtx);
    await flushMicrotasks();
    mock.timers.tick(TYPING_PAUSE_MS);
    const searchRows = await pendingSearch;
    assert.deepEqual(
      searchRows.map((r) => r.id),
      ["cmd:new-page-query"],
    );
    assert.equal(
      searchRows.some((r) => r.subtitle === "Flash sees only the pages you shared when you signed in"),
      false,
    );
  } finally {
    mock.timers.reset();
    stub.restore();
  }
});

test("mid_request_signin_to_token_fallback_invalidates_account_a_memos_and_token_kind", async () => {
  const state = new NotionState();
  state.setSettings({ token: "test-token-not-real-pasted-b", parent: "" });
  const oauthA = { accessToken: "test-token-not-real-oauth-a", scopes: [] };
  const pageA = notionPage({
    id: "page-a",
    properties: { title: { id: "title", type: "title", title: [{ plain_text: "Account A Secret" }] } },
  });
  const pageB = notionPage({
    id: "page-b",
    properties: { title: { id: "title", type: "title", title: [{ plain_text: "Account B Page" }] } },
  });

  const stub = stubFetch([
    notionEntry("POST", "/search?filter_properties=title", { results: [pageA] }),
    notionEntry("GET", "/pages/page-a/markdown?markdown_version=v2", { markdown: "Secret A" }),
    notionEntry("POST", "/search?filter_properties=title", { code: "unauthorized" }, 401),
    notionEntry("POST", "/search?filter_properties=title", { results: [pageB] }),
    notionEntry("POST", "/search?filter_properties=title", { results: [pageB] }),
    notionEntry("GET", "/pages/page-a/markdown?markdown_version=v2", { markdown: "From B" }),
    notionEntry("GET", "/users/me", { bot: { owner: { type: "workspace" } } }),
  ]);

  try {
    await state.prepareCredential(fakeContext({ auth: oauthA }));
    const recentA = await state.loadRecent(fakeContext({ auth: oauthA }));
    assert.equal(recentA.ok, true);
    const previewA = await state.loadPreview("page-a", fakeContext({ auth: oauthA }));
    assert.equal(previewA.ok && previewA.markdown, "Secret A");

    // Mid-request fallback on searchPages must immediately invalidate Account A's memos.
    const fallbackSearch = await state.searchPages(
      "secret",
      fakeContext({ auth: [oauthA, "signInRequired"] }),
    );
    assert.equal(fallbackSearch.ok, true);
    if (fallbackSearch.ok) {
      assert.equal(fallbackSearch.credential, "token");
      assert.equal(fallbackSearch.items[0]!.id, "page-b");
    }

    // Even without calling prepareCredential again, recentMemo & previewMemo are invalidated and
    // create target checks /users/me under the pasted token.
    const recentB = await state.loadRecent(pastedCtx());
    assert.equal(recentB.ok, true);
    if (recentB.ok) {
      assert.equal(recentB.items[0]!.id, "page-b");
    }
    const previewB = await state.loadPreview("page-a", pastedCtx());
    assert.equal(previewB.ok && previewB.markdown, "From B");

    const createTarget = await state.ensureCreateTarget(pastedCtx());
    assert.deepEqual(createTarget, { needsParentSetting: true, reason: "missing_for_internal" });
    assert.equal(stub.requests.length, 7);
  } finally {
    stub.restore();
  }
});
