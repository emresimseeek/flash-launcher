import assert from "node:assert/strict";
import { test } from "node:test";
import { startPlugin } from "#flash/testing";

test("empty query shows search prompt", async () => {
  const session = await startPlugin(new URL("..", import.meta.url));
  try {
    const reply = await session.query("");
    assert.equal(reply.rows.length, 1);
    assert.equal(reply.rows[0]?.id, "prompt");
  } finally {
    await session.close();
  }
});
