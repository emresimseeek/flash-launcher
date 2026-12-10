// "slow" waits until cancelled (or 20 s); any other text answers at once.
import type { Plugin } from "../../../../../sdk/types/index.js";

export default {
  async query(text, ctx) {
    if (text === "slow") {
      await new Promise<void>((resolve, reject) => {
        const timer = setTimeout(resolve, 20_000);
        ctx.signal.addEventListener("abort", () => {
          clearTimeout(timer);
          reject(new Error("cancelled"));
        });
      });
    }
    return [{ id: "r", title: text }];
  },
} satisfies Plugin;
