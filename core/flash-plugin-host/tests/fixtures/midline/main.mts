// Writes half a protocol line straight to fd 1, past the runner, then exits.
import { writeSync } from "node:fs";
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  query() {
    writeSync(1, '{"jsonrpc":"2.0","id":1,"res');
    process.exit(3);
  },
} satisfies Plugin;
