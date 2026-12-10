import assert from "node:assert/strict";
import { test } from "node:test";
import { startPlugin } from "#flash/testing";

test("shows sign-in prompt when no OAuth token is present", async () => {
  const session = await startPlugin(new URL("..", import.meta.url));
  try {
    const reply = await session.query("");
    assert.equal(reply.state, "ready");
    assert.equal(reply.rows.length, 1);
    assert.equal(reply.rows[0]?.id, "sign-in-hint");
  } finally {
    await session.close();
  }
});
