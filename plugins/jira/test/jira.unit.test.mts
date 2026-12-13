import assert from "node:assert/strict";
import { mock, test } from "node:test";

import { TYPING_PAUSE_MS } from "#flash/helpers";
import { fakeContext, stubFetch } from "#flash/testing";
import { createJiraPlugin } from "../main.ts";
import { encodeBase64Utf8, extractAdfText } from "../src/client.ts";
import { CREATE_JIRA_FORM_ID } from "../src/pages.ts";

test("encodeBase64Utf8 and extractAdfText handle Basic auth and ADF markdown", () => {
  assert.equal(encodeBase64Utf8("ada@acme.dev:secret123"), "YWRhQGFjbWUuZGV2OnNlY3JldDEyMw==");
  const text = extractAdfText({
    type: "doc",
    version: 1,
    content: [
      { type: "heading", attrs: { level: 2 }, content: [{ type: "text", text: "Overview" }] },
      {
        type: "paragraph",
        content: [
          { type: "text", text: "First line with " },
          { type: "text", text: "bold", marks: [{ type: "strong" }] },
          { type: "text", text: " and " },
          { type: "text", text: "tls", marks: [{ type: "code" }] },
        ],
      },
      {
        type: "bulletList",
        content: [
          { type: "listItem", content: [{ type: "paragraph", content: [{ type: "text", text: "Rotate certs" }] }] },
        ],
      },
      {
        type: "codeBlock",
        attrs: { language: "bash" },
        content: [{ type: "text", text: "curl -I https://example.com" }],
      },
    ],
  });
  assert.ok(text.includes("### Overview"));
  assert.ok(text.includes("**bold**"));
  assert.ok(text.includes("`tls`"));
  assert.ok(text.includes("- Rotate certs"));
  assert.ok(text.includes("```bash\ncurl -I https://example.com\n```"));
});

test("missing credentials returns setup row and emptyView without network requests", async () => {
  const stub = stubFetch([]);
  try {
    const plugin = createJiraPlugin();
    const ctx = fakeContext();
    await plugin.start?.({ apiToken: "tok" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "setup:jira-config");
    assert.ok(ans.rows[0]?.subtitle?.includes("Cloud ID"));
    assert.equal(ans.emptyView?.title, "Jira Cloud setup required");
    assert.equal(stub.requests.length, 0);
  } finally {
    stub.restore();
  }
});

test("issues command queries Atlassian gateway with Basic auth and parses ADF", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.atlassian.com/ex/jira/cloud-123/rest/api/3/search/jql?jql=key%20%3D%20%22PLAT-42%22%20ORDER%20BY%20updated%20DESC&maxResults=25&fields=summary%2Cstatus%2Cpriority%2Cissuetype%2Cassignee%2Cproject%2Cupdated%2Cdescription%2Clabels",
      status: 200,
      body: JSON.stringify({
        issues: [
          {
            id: "10042",
            key: "PLAT-42",
            self: "https://acme.atlassian.net/rest/api/3/issue/10042",
            fields: {
              summary: "Upgrade gateway TLS",
              status: { name: "In Progress", statusCategory: { key: "indeterminate" } },
              priority: { name: "High" },
              issuetype: { name: "Task" },
              assignee: { displayName: "Ada Lovelace" },
              project: { key: "PLAT", name: "Platform" },
              updated: "2026-12-11T09:30:00.000+0000",
              labels: ["infra"],
              description: {
                type: "doc",
                version: 1,
                content: [{ type: "paragraph", content: [{ type: "text", text: "Rotate edge certs." }] }],
              },
            },
          },
        ],
      }),
    },
  ]);

  try {
    const plugin = createJiraPlugin();
    const ctx = fakeContext();
    await plugin.start?.({ apiToken: "secret", cloudId: "cloud-123", email: "ada@acme.dev" }, ctx);
    const pending = Promise.resolve(plugin.query("PLAT-42", ctx));
    await Promise.resolve();
    mock.timers.tick(TYPING_PAUSE_MS);
    const ans = await pending;
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.window, "studio");
    assert.equal(ans.rows[0]?.title, "Upgrade gateway TLS");
    assert.equal(ans.rows[0]?.subtitle, "Ada Lovelace · Task");
    assert.equal(ans.rows[0]?.accessory, "2026-12-11");
    assert.deepEqual(ans.rows[0]?.badges, [
      { text: "PLAT-42", tone: "accent" },
      { text: "In Progress", tone: "accent" },
      { text: "High", tone: "warning" },
    ]);
    assert.ok(ans.rows[0]?.actions?.some((a) => a.title === "Copy JQL Query"));
    assert.ok(ans.rows[0]?.detail?.markdown.includes("Rotate edge certs."));
    assert.equal(
      stub.requests[0]?.headers["authorization"],
      `Basic ${encodeBase64Utf8("ada@acme.dev:secret")}`,
    );
  } finally {
    stub.restore();
    mock.timers.reset();
  }
});

test("create form validates fields and creates issue via gateway", async () => {
  const stub = stubFetch([
    {
      method: "POST",
      url: "https://api.atlassian.com/ex/jira/cloud-123/rest/api/3/issue",
      status: 201,
      body: JSON.stringify({ id: "20001", key: "PLAT-99" }),
    },
  ]);

  try {
    const plugin = createJiraPlugin();
    const ctx = Object.assign(fakeContext(), { command: "create" });
    await plugin.start?.({ apiToken: "secret", cloudId: "cloud-123", email: "ada@acme.dev" }, ctx);

    const openAct = await plugin.action?.(
      { id: "cmd:create-jira" },
      { id: "openCreateForm", data: { summary: "Investigate latency" } },
      ctx,
    );
    assert.equal(openAct?.then?.kind, "push");

    const invalid = await plugin.submit?.(
      { id: CREATE_JIRA_FORM_ID },
      { projectKey: "", summary: "", issueType: "Bug" },
      ctx,
    );
    assert.ok(invalid?.errors?.["projectKey"]);
    assert.ok(invalid?.errors?.["summary"]);

    const res = await plugin.submit?.(
      { id: CREATE_JIRA_FORM_ID },
      {
        projectKey: "plat",
        issueType: "Bug",
        summary: "Investigate latency",
        priority: "High",
        description: "Observed spike on EU edge.",
      },
      ctx,
    );
    assert.equal(res?.message, "Created PLAT-99");
    assert.equal(res?.then?.kind, "replace");
    assert.equal(stub.requests.length, 1);
  } finally {
    stub.restore();
  }
});

test("HTTP 403 returns no access error row and retry clears cache", async () => {
  const stub = stubFetch([
    {
      method: "GET",
      url: "https://api.atlassian.com/ex/jira/cloud-123/rest/api/3/search/jql?jql=updated%20%3E%3D%20-90d%20ORDER%20BY%20updated%20DESC&maxResults=25&fields=summary%2Cstatus%2Cpriority%2Cissuetype%2Cassignee%2Cproject%2Cupdated%2Cdescription%2Clabels",
      status: 403,
      body: JSON.stringify({ errorMessages: ["Forbidden"] }),
    },
  ]);

  try {
    const plugin = createJiraPlugin();
    const ctx = fakeContext();
    await plugin.start?.({ apiToken: "secret", cloudId: "cloud-123", email: "ada@acme.dev" }, ctx);
    const ans = await plugin.query("", ctx);
    assert.ok(!Array.isArray(ans));
    assert.equal(ans.rows[0]?.id, "error");
    assert.equal(ans.rows[0]?.title, "No access in Jira Cloud");

    const retry = await plugin.action?.({ id: "error" }, { id: "retry" }, ctx);
    assert.deepEqual(retry, { refresh: true });
  } finally {
    stub.restore();
  }
});
