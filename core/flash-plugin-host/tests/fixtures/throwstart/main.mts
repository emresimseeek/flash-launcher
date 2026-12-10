// Throws from start.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  start() {
    throw new Error("no start");
  },
  query() {
    return [];
  },
} satisfies Plugin;
