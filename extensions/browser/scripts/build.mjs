#!/usr/bin/env node
import { cp, mkdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const EXTENSION_ROOT = path.resolve(__dirname, "..");
export const TARGETS = Object.freeze(["chromium", "firefox", "safari"]);

async function ensureFileExists(filePath) {
  try {
    const info = await stat(filePath);
    return info.isFile();
  } catch {
    return false;
  }
}

export async function validateManifest(manifest, rootDir = EXTENSION_ROOT) {
  if (!manifest || typeof manifest !== "object") {
    throw new Error("Manifest must be a JSON object.");
  }
  if (manifest.manifest_version !== 3) {
    throw new Error(`Expected manifest_version 3, got ${manifest.manifest_version}.`);
  }

  const assetPaths = new Set();
  if (manifest.background?.service_worker) {
    assetPaths.add(manifest.background.service_worker);
  }
  if (Array.isArray(manifest.background?.scripts)) {
    for (const script of manifest.background.scripts) {
      assetPaths.add(script);
    }
  }
  if (manifest.action?.default_popup) {
    assetPaths.add(manifest.action.default_popup);
  }
  for (const iconMap of [manifest.icons, manifest.action?.default_icon]) {
    if (iconMap && typeof iconMap === "object") {
      for (const rel of Object.values(iconMap)) {
        assetPaths.add(rel);
      }
    }
  }
  if (Array.isArray(manifest.web_accessible_resources)) {
    for (const entry of manifest.web_accessible_resources) {
      for (const rel of entry.resources || []) {
        assetPaths.add(rel);
      }
    }
  }

  for (const rel of assetPaths) {
    const abs = path.join(rootDir, rel);
    if (!(await ensureFileExists(abs))) {
      throw new Error(`Manifest references missing asset: ${rel}`);
    }
  }
}

export async function buildTarget(target, outRoot = path.join(EXTENSION_ROOT, "dist")) {
  if (!TARGETS.includes(target)) {
    throw new Error(`Unsupported target "${target}". Expected one of: ${TARGETS.join(", ")}`);
  }

  const manifestSrc = path.join(EXTENSION_ROOT, `manifest.${target}.json`);
  const manifestRaw = await readFile(manifestSrc, "utf8");
  const manifest = JSON.parse(manifestRaw);
  await validateManifest(manifest, EXTENSION_ROOT);

  const targetDir = path.join(outRoot, target);
  await rm(targetDir, { recursive: true, force: true });
  await mkdir(targetDir, { recursive: true });

  await cp(path.join(EXTENSION_ROOT, "src"), path.join(targetDir, "src"), {
    recursive: true,
  });
  await writeFile(
    path.join(targetDir, "manifest.json"),
    `${JSON.stringify(manifest, null, 2)}\n`,
    "utf8",
  );

  return { target, outDir: targetDir, manifest };
}

export async function buildAll(outRoot = path.join(EXTENSION_ROOT, "dist")) {
  const results = [];
  for (const target of TARGETS) {
    results.push(await buildTarget(target, outRoot));
  }
  return results;
}

function parseCliArgs(argv) {
  let target = "all";
  let outRoot = path.join(EXTENSION_ROOT, "dist");

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--target" && argv[i + 1]) {
      target = argv[i + 1];
      i += 1;
    } else if (arg === "--out" && argv[i + 1]) {
      outRoot = path.resolve(argv[i + 1]);
      i += 1;
    }
  }

  return { target, outRoot };
}

const isMain =
  process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  const { target, outRoot } = parseCliArgs(process.argv.slice(2));
  const built =
    target === "all" ? await buildAll(outRoot) : [await buildTarget(target, outRoot)];
  for (const item of built) {
    process.stdout.write(`Built ${item.target} -> ${item.outDir}\n`);
  }
}
