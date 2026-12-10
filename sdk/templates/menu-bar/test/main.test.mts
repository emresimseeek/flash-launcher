import assert from "node:assert/strict";
import { test } from "node:test";
import { startPlugin } from "#flash/testing";

test("returns a menu-bar item", async () => {
  const session = await startPlugin(new URL("..", import.meta.url));
  try {
    const reply = await session.menu("open");
    assert.equal(reply.failed, undefined);
    assert.equal(reply.menu?.title, "1");
  } finally {
    await session.close();
  }
});
