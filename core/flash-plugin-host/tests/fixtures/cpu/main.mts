// A query that spins the CPU, so even the runner's loading timer never fires; bounded to 20 s.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  query() {
    const end = Date.now() + 20_000;
    while (Date.now() < end) {
      // spin
    }
    return [];
  },
} satisfies Plugin;
