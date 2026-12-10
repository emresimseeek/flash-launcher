import type { Plugin } from "../../types/index.js";

export default {
  async query(text, ctx) {
    if (text === "down") {
      const res = await ctx.transfer("https://speed.example/__down?bytes=100000", {
        direction: "download",
        bytes: 100_000,
        maxMs: 2000,
      });
      return [{ id: "down", title: JSON.stringify(res) }];
    }
    const up = await ctx.transfer("https://speed.example/__up", {
      direction: "upload",
      bytes: 50_000,
      maxMs: 1500,
    });
    return [{ id: "up", title: JSON.stringify(up) }];
  },
} satisfies Plugin;
