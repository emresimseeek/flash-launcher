import assert from "node:assert/strict";
import { test } from "node:test";
import { startPlugin } from "#flash/testing";

test("returns grid items", async () => {
  const session = await startPlugin(new URL("..", import.meta.url));
  try {
    const reply = await session.query("");
    assert.equal(reply.rows.length, 4);
  } finally {
    await session.close();
  }
});
