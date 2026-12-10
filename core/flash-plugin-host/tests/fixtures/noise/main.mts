// Writes to every console method and to stdout directly, then answers.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  query(text) {
    console.log("log noise {");
    console.error("error noise");
    console.warn({ a: 1 });
    process.stdout.write("direct stdout noise\n");
    return [{ id: "r", title: text }];
  },
} satisfies Plugin;
