// Rows in a fixed order that sorting would change.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  query(text) {
    return ["z", "a", "m"].map((id) => ({ id, title: `${id} ${text}` }));
  },
} satisfies Plugin;
