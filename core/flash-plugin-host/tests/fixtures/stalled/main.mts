// Answers start, then blocks its own event loop for 20 s at most, so it reads nothing more.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  start() {
    setTimeout(() => {
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20_000);
    }, 10);
  },
  query() {
    return [];
  },
} satisfies Plugin;
