// Starts a looping grandchild in the plugin's process group and writes both pids into its data folder.
// The grandchild ends by itself after 5 s.
import { spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  start() {
    // A fixed 5 s life, so only the group kill can end it within the test's one second.
    const code = "setTimeout(() => {}, 5000);";
    const child = spawn(process.execPath, ["-e", code], { stdio: ["ignore", "ignore", "ignore"] });
    writeFileSync("pids", `${process.pid}\n${child.pid}`);
  },
  query() {
    return [];
  },
} satisfies Plugin;
