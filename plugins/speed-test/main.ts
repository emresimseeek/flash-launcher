import type { ActionResult, Plugin, QueryAnswer, QueryContext } from "#flash";

import { formatLatencyMs, formatThroughput } from "./src/format.ts";
import { buildQueryAnswer, handleAction, handleQuery, loadResult } from "./src/state.ts";

export default {
  async query(text: string, ctx: QueryContext): Promise<QueryAnswer> {
    const rows = await handleQuery(text, ctx);
    return buildQueryAnswer(rows, ctx);
  },

  commands: {
    async "quick-hud"(_args, ctx) {
      const saved = await loadResult(ctx.storage);
      if (saved) {
        const parts: string[] = [];
        if (saved.downloadBps !== undefined) parts.push(`↓ ${formatThroughput(saved.downloadBps)}`);
        if (saved.uploadBps !== undefined) parts.push(`↑ ${formatThroughput(saved.uploadBps)}`);
        if (saved.latencyMs !== undefined) parts.push(`${formatLatencyMs(saved.latencyMs)}`);
        const hud = parts.join(" · ").slice(0, 64) || "Speed Test Ready";
        ctx.hud?.(hud, "bolt");
        return { message: hud, hud };
      }
      ctx.hud?.("Open Speed Test to measure", "bolt");
      return { message: "No cached measurement yet: open Speed Test to measure", hud: "Run Speed Test" };
    },
  },

  action(_row, act): ActionResult {
    return handleAction(act.id);
  },
} satisfies Plugin;
