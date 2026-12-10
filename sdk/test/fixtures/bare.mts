// A runner test plugin without an action handler, and with an open timer it never clears.
import type { Plugin } from "../../types/index.js";

setInterval(() => {}, 60_000);

export default {
  query() {
    return [];
  },
} satisfies Plugin;
