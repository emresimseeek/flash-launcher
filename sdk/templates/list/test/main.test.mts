import assert from "node:assert/strict";
import { test } from "node:test";
import { startPlugin } from "#flash/testing";

test("lists rows and filters by query", async () => {
  const session = await startPlugin(new URL("..", import.meta.url));
  try {
    const all = await session.query("");
    assert.equal(all.rows.length, 2);
    const filtered = await session.query("docs");
    assert.equal(filtered.rows.length, 1);
    assert.equal(filtered.rows[0]?.id, "docs");
  } finally {
    await session.close();
  }
});
