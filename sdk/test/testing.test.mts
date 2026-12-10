import assert from "node:assert/strict";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";

import { harnessArgs } from "../types/testing.mts";

test("harnessArgs enables --box automatically when FLASH_TEST_BOX=1 and options.box is omitted", () => {
  assert.deepEqual(harnessArgs("/tmp/demo-plugin", undefined, { FLASH_TEST_BOX: "1" }), [
    "harness",
    "--box",
    "/tmp/demo-plugin",
  ]);
  assert.deepEqual(harnessArgs("/tmp/demo-plugin", {}, { FLASH_TEST_BOX: "1" }), [
    "harness",
    "--box",
    "/tmp/demo-plugin",
  ]);
});

test("harnessArgs honors explicit box: false even when FLASH_TEST_BOX=1", () => {
  assert.deepEqual(harnessArgs("/tmp/demo-plugin", { box: false }, { FLASH_TEST_BOX: "1" }), [
    "harness",
    "/tmp/demo-plugin",
  ]);
});

test("harnessArgs honors explicit box: true regardless of FLASH_TEST_BOX", () => {
  assert.deepEqual(harnessArgs("/tmp/demo-plugin", { box: true }, {}), [
    "harness",
    "--box",
    "/tmp/demo-plugin",
  ]);
  assert.deepEqual(harnessArgs("/tmp/demo-plugin", { box: true }, { FLASH_TEST_BOX: "1" }), [
    "harness",
    "--box",
    "/tmp/demo-plugin",
  ]);
  assert.deepEqual(harnessArgs("/tmp/demo-plugin", { box: true }, { FLASH_TEST_BOX: "0" }), [
    "harness",
    "--box",
    "/tmp/demo-plugin",
  ]);
});

test("harnessArgs defaults to Node mode when options.box is omitted and FLASH_TEST_BOX is not 1", () => {
  for (const env of [
    {},
    { FLASH_TEST_BOX: undefined },
    { FLASH_TEST_BOX: "" },
    { FLASH_TEST_BOX: "0" },
    { FLASH_TEST_BOX: "true" },
  ]) {
    assert.deepEqual(harnessArgs("/tmp/demo-plugin", undefined, env), [
      "harness",
      "/tmp/demo-plugin",
    ]);
  }
});

test("harnessArgs reads process.env.FLASH_TEST_BOX by default and forwards all flags", () => {
  const previous = process.env["FLASH_TEST_BOX"];
  try {
    process.env["FLASH_TEST_BOX"] = "1";
    const folderPath = resolve("demo-plugin");
    const fixturePath = join(folderPath, "net.json");
    const folderUrl = pathToFileURL(folderPath);
    const fixtureUrl = pathToFileURL(fixturePath);
    assert.deepEqual(
      harnessArgs(folderUrl, {
        token: "tok-1",
        tokenOnRefresh: "tok-2",
        netFixture: fixtureUrl,
        os: "windows",
      }),
      [
        "harness",
        "--box",
        "--token",
        "tok-1",
        "--token-on-refresh",
        "tok-2",
        "--net-fixture",
        fixturePath,
        "--os",
        "windows",
        folderPath,
      ],
    );
    assert.deepEqual(harnessArgs("/tmp/demo-plugin", { box: false }), [
      "harness",
      "/tmp/demo-plugin",
    ]);

    delete process.env["FLASH_TEST_BOX"];
    assert.deepEqual(harnessArgs("/tmp/demo-plugin"), ["harness", "/tmp/demo-plugin"]);
  } finally {
    if (previous === undefined) {
      delete process.env["FLASH_TEST_BOX"];
    } else {
      process.env["FLASH_TEST_BOX"] = previous;
    }
  }
});
