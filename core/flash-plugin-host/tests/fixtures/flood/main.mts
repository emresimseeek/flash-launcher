// "flood" logs 2001 lines at once; "big" answers a row whose title makes a 2 MiB line.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  query(text, ctx) {
    if (text === "flood") {
      for (let i = 0; i < 2001; i++) {
        ctx.log("info", "x");
      }
      return [];
    }
    return [{ id: "r", title: "b".repeat(2 * 1024 * 1024) }];
  },
} satisfies Plugin;
