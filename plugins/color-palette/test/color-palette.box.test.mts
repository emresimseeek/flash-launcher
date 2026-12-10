import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = fileURLToPath(new URL("..", import.meta.url));
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(join(PLUGIN_DIR, "plugin.wasm"));

test("color-palette boots cleanly, generates 50..950 scale, exports .css via CopyFile, and logs nothing", async () => {
  const session = await startPlugin(PLUGIN_DIR, { box: USE_BOX });
  after(() => session.close());

  const initial = await session.query("");
  assert.equal(initial.state, "ready");
  assert.equal(initial.failed, undefined);
  assert.equal(initial.rows[0]?.id, "scale-overview");
  assert.equal(initial.rows.length, 12);

  const actions = initial.rows[0]!.actions ?? [];
  const cssCopyIdx = actions.findIndex((a) => a.title === "Copy CSS Variables");
  assert.ok(cssCopyIdx >= 0);
  const cssCopyRes = await session.run(initial.rows[0]!, cssCopyIdx);
  assert.equal(cssCopyRes.then?.kind, "copyText");
  if (cssCopyRes.then?.kind === "copyText") {
    assert.ok(cssCopyRes.then.text.includes("--color-cobalt-50:"));
    assert.ok(cssCopyRes.then.text.includes("--color-cobalt-950:"));
  }

  const saveIdx = actions.findIndex((a) => a.title === "Save .css Tokens");
  assert.ok(saveIdx >= 0);
  const saveRes = await session.run(initial.rows[0]!, saveIdx);
  assert.equal(saveRes.failed, undefined);
  assert.equal(saveRes.then?.kind, "copyFile");
  if (saveRes.then?.kind === "copyFile") {
    assert.ok(saveRes.then.path.endsWith(".css"));
  }

  // Live custom hex color query
  const custom = await session.query("#EED6A5");
  assert.equal(custom.state, "ready");
  assert.ok(custom.rows[0]?.title.includes("#EED6A5"));

  const logs = await session.log();
  assert.equal(logs.length, 0);
});
