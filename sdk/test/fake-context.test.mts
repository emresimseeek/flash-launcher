// fakeContext's opt-in host limits, checked against the values the host itself uses.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { HOST_LIMITS, fakeContext } from "../types/testing.mts";
import type { Row } from "../types/protocol.d.ts";

const CORE = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "core");

function capError(code: string, message: string): (err: unknown) => boolean {
  return (err: unknown) => {
    const e = err as { name?: unknown; code?: unknown; message?: unknown };
    assert.equal(e.name, "CapabilityError");
    assert.equal(e.code, code);
    assert.equal(e.message, message);
    return true;
  };
}

function rustConst(source: string, name: string): number {
  const match = new RegExp(`const ${name}: \\w+ = ([^;]+);`).exec(source);
  assert.ok(match, `${name} not found`);
  return match[1]!
    .split("*")
    .map((part) => Number(part.trim().replaceAll("_", "")))
    .reduce((a, b) => a * b, 1);
}

test("HOST_LIMITS matches the host's own constants", () => {
  const limits = readFileSync(join(CORE, "flash-plugin-protocol", "src", "limits.rs"), "utf8");
  const path = readFileSync(join(CORE, "flash-plugin-capabilities", "src", "path.rs"), "utf8");
  for (const name of [
    "CAP_KEY_MAX_BYTES",
    "CAP_VALUE_MAX_BYTES",
    "CAP_REQUEST_BODY_BYTES",
    "STORAGE_BYTES",
    "STORAGE_MAX_KEYS",
    "RUN_ID_BYTES",
    "RUN_DATA_BYTES",
  ] as const) {
    assert.equal(HOST_LIMITS[name], rustConst(limits, name), name);
  }
  for (const name of ["MAX_PATH_BYTES", "MAX_COMPONENTS", "MAX_COMPONENT_BYTES"] as const) {
    assert.equal(HOST_LIMITS[name], rustConst(path, name), name);
  }
  const reserved = /WINDOWS_RESERVED: &\[&str\] = &\[([^\]]+)\]/.exec(path);
  assert.ok(reserved);
  assert.deepEqual(
    [...HOST_LIMITS.WINDOWS_RESERVED],
    reserved[1]!.split(",").map((s) => s.trim().replaceAll('"', "")).filter((s) => s !== ""),
  );
});

test("without limits, fakeContext stays a permissive in-memory stub", async () => {
  const ctx = fakeContext();
  await ctx.storage.set("", "x".repeat(HOST_LIMITS.CAP_VALUE_MAX_BYTES + 1));
  await ctx.files.write("../outside", "data");
  ctx.update([{ id: "r", title: "t", actions: [{ kind: "run", id: "", title: "Run", data: "x".repeat(5000) }] }]);
  assert.equal(ctx.updates.length, 1);
});

test("limits: storage keys must be 1-256 UTF-8 bytes on get, set and delete", async () => {
  const { storage } = fakeContext({ limits: true });
  const bad = capError("INVALID_PARAMS", "invalid key length");
  await assert.rejects(storage.set("", "v"), bad);
  await assert.rejects(storage.get("é".repeat(129)), bad);
  await assert.rejects(storage.delete("k".repeat(257)), bad);
  await storage.set("k".repeat(256), "v");
  assert.equal(await storage.get("k".repeat(256)), "v");
});

test("limits: a storage value over 512 KiB of UTF-8 is refused", async () => {
  const { storage, storageMap } = fakeContext({ limits: true });
  const quota = capError("QUOTA", "value exceeds 512 KiB limit");
  await assert.rejects(storage.set("a", "é".repeat(HOST_LIMITS.CAP_VALUE_MAX_BYTES / 2 + 1)), quota);
  assert.equal(storageMap.size, 0);
  await storage.set("a", "x".repeat(HOST_LIMITS.CAP_VALUE_MAX_BYTES));
});

test("limits: storage refuses a write that takes the serialized file over 1 MiB", async () => {
  const { storage, storageMap } = fakeContext({ limits: true });
  const full = capError("QUOTA", "storage byte limit exceeded");
  const a = "x".repeat(HOST_LIMITS.CAP_VALUE_MAX_BYTES);
  await storage.set("a", a);
  // {"a":"...","b":"..."} adds 15 bytes of JSON around the two values.
  const room = HOST_LIMITS.STORAGE_BYTES - a.length - 15;
  await assert.rejects(storage.set("b", "y".repeat(room + 1)), full);
  // A quote is one byte of UTF-8 but two in the serialized file.
  await assert.rejects(storage.set("b", '"'.repeat(Math.ceil((room + 1) / 2))), full);
  await storage.set("b", "y".repeat(room));
  await storage.set("b", "y".repeat(room));
  assert.equal(storageMap.get("b")?.length, room);
});

test("limits: storage holds at most 1000 keys", async () => {
  const { storage } = fakeContext({ limits: true });
  for (let i = 0; i < HOST_LIMITS.STORAGE_MAX_KEYS; i += 1) {
    await storage.set(`k${i}`, "v");
  }
  await assert.rejects(storage.set("one-more", "v"), capError("QUOTA", "storage key limit exceeded"));
  await storage.set("k0", "changed");
  await storage.delete("k1");
  await storage.set("one-more", "v");
});

test("limits: cache checks key and value size", async () => {
  const { cache } = fakeContext({ limits: true });
  await assert.rejects(cache.set("", "v"), capError("INVALID_PARAMS", "invalid key length"));
  await assert.rejects(cache.get(""), capError("INVALID_PARAMS", "invalid key length"));
  await assert.rejects(
    cache.set("k", "x".repeat(HOST_LIMITS.CAP_VALUE_MAX_BYTES + 1)),
    capError("QUOTA", "value exceeds 512 KiB limit"),
  );
  await cache.set("k", "v");
});

test("limits: files paths follow the host's relative path rule", async () => {
  const { files } = fakeContext({ limits: true });
  const cases: Array<[string, string]> = [
    ["", "invalid file path"],
    ["/abs.txt", "invalid file path"],
    ["dir/", "invalid file path"],
    ["a\\b.txt", "invalid file path"],
    ["C:x.txt", "invalid file path"],
    ["nul\0.txt", "invalid file path"],
    ["café.txt", "invalid file path"],
    [`${"a/".repeat(127)}ab`, "invalid file path"],
    ["a/b/c/d/e/f/g/h/i", "path depth exceeds limit"],
    ["a//b", "invalid path component length"],
    ["x".repeat(65), "invalid path component length"],
    ["../up.txt", "hidden or dot path component not allowed"],
    ["dir/./a.txt", "hidden or dot path component not allowed"],
    [".hidden", "hidden or dot path component not allowed"],
    ["a b.txt", "invalid character in path component"],
    ["con.txt", "reserved file name not allowed"],
    ["dir/Lpt9", "reserved file name not allowed"],
  ];
  for (const [path, message] of cases) {
    const denied = capError("DENIED", message);
    await assert.rejects(files.write(path, "x"), denied, path);
    await assert.rejects(files.read(path), denied, path);
    await assert.rejects(files.delete(path), denied, path);
  }
  await files.write("notes/2026-12.v1_final-copy.txt", "ok");
  await files.read("a/b/c/d/e/f/g/h");
  await files.write("conx.txt", "ok");
  assert.deepEqual(await files.list(), []);
  assert.deepEqual(await files.list(""), []);
  await assert.rejects(files.list(".."), capError("DENIED", "hidden or dot path component not allowed"));
  await assert.rejects(
    files.download("https://example.com/a", "../a"),
    capError("DENIED", "hidden or dot path component not allowed"),
  );
});

test("limits: files.write refuses a body over 512 KiB before looking at the path", async () => {
  const { files } = fakeContext({ limits: true });
  const big = new Uint8Array(HOST_LIMITS.CAP_REQUEST_BODY_BYTES + 1);
  await assert.rejects(files.write("../bad", big), capError("QUOTA", "write body exceeds request cap"));
  await assert.rejects(
    files.write("ok.txt", "é".repeat(HOST_LIMITS.CAP_REQUEST_BODY_BYTES / 2 + 1)),
    capError("QUOTA", "write body exceeds request cap"),
  );
  await files.write("ok.bin", new Uint8Array(HOST_LIMITS.CAP_REQUEST_BODY_BYTES));
});

test("limits: ctx.update refuses run actions the host would drop", () => {
  const ctx = fakeContext({ limits: true });
  const row = (action: Record<string, unknown>): Row[] => [
    { id: "row-1", title: "t", actions: [{ kind: "copyText", title: "Copy", text: "c" }, { kind: "run", title: "Run", ...action } as never] },
  ];
  // JSON.stringify of a string adds its two quotes.
  const fits = "x".repeat(HOST_LIMITS.RUN_DATA_BYTES - 2);
  ctx.update(row({ id: "go", data: fits }));
  ctx.update(row({ id: "go", data: null }));
  ctx.update(row({ id: "r".repeat(HOST_LIMITS.RUN_ID_BYTES) }));
  assert.equal(ctx.updates.length, 3);
  assert.throws(() => ctx.update(row({ id: "go", data: `${fits}x` })), /row-1.*go.*4097 bytes.*4096/);
  assert.throws(() => ctx.update(row({ id: "go", data: { s: "é".repeat(2100) } })), /run data/);
  assert.throws(() => ctx.update(row({ id: "" })), /run id/);
  assert.throws(() => ctx.update(row({ id: "r".repeat(HOST_LIMITS.RUN_ID_BYTES + 1) })), /run id/);
  assert.equal(ctx.updates.length, 3);
});
