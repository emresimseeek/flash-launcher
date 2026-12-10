// Throws from every query.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  query() {
    throw new Error("boom");
  },
} satisfies Plugin;
