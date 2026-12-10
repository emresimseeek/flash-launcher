import assert from "node:assert/strict";
import { test } from "node:test";
import { startPlugin } from "#flash/testing";

test("transforms selection input", async () => {
  const session = await startPlugin(new URL("..", import.meta.url));
  try {
    const set = await session.input("Hello Flash", "selection");
    assert.equal(set.failed, undefined);
    const reply = await session.query("");
    assert.equal(reply.rows[0]?.title, "HELLO FLASH");
  } finally {
    await session.close();
  }
});
