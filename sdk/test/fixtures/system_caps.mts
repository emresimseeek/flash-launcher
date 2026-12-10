import type { EnvInfo, QueryContext } from "../../types/index.d.ts";

const seenEnvs: EnvInfo[] = [];

export default {
  start(_settings: unknown, ctx: QueryContext) {
    if (ctx.env) {
      seenEnvs.push(ctx.env);
    }
  },
  envChanged(env: EnvInfo) {
    seenEnvs.push(env);
  },
  async query(text: string, ctx: QueryContext) {
    if (text === "env") {
      return [{ id: "env", title: JSON.stringify({ current: ctx.env, seen: seenEnvs }) }];
    }
    if (text === "m4") {
      const notes = await ctx.notes!.list();
      const saved = await ctx.notes!.save({ title: "Hi", body: "Body" });
      const qr = await ctx.util!.qr("https://example.com");
      const calc = await ctx.util!.calc("2 + 2");
      return [{ id: "m4", title: JSON.stringify({ notes, saved, qr, calc }) }];
    }
    if (text === "m5") {
      await ctx.updateCommandMetadata!({ subtitle: "3 open PRs" });
      await ctx.launchCommand!({ command: "sync", args: ["main"] });
      return [{ id: "m5", title: JSON.stringify({ command: ctx.command, args: ctx.arguments }) }];
    }
    if (text === "m6a") {
      ctx.toast!({ id: "t1", style: "animated", title: "Loading", message: "Working" });
      ctx.hud!("Done", "check");
      return {
        layout: { kind: "list", splitView: true },
        filter: { placeholder: "Status", selected: ctx.filter ?? "open", options: [{ value: "open", title: "Open" }] },
        pagination: { hasMore: true, cursor: "next-2" },
        rows: [
          {
            id: "r1",
            title: JSON.stringify({ filter: ctx.filter, cursor: ctx.cursor, view: ctx.view }),
            section: "Pinned",
            icon: "code",
            badges: [{ text: "Open", tone: "success" }],
            detail: { markdown: "## Detail" },
            actions: [{ kind: "copyText", title: "Copy", text: "ok", section: "Main", shortcut: "cmd+shift+c" }],
          },
        ],
      };
    }
    if (text === "v113") {
      ctx.update(
        [{ id: "dl", title: "Download", metric: { value: "100 Mbps", progress: 0.5, tone: "accent" } }],
        { kind: "dashboard", columns: 3 },
        { hero: "dl" },
      );
      return {
        layout: { kind: "dashboard", columns: 3 },
        hero: "dl",
        rows: [
          {
            id: "dl",
            title: "Download",
            metric: { value: "412.6 Mbps", progress: 0.825, tone: "success", series: [10, 20, 30] },
          },
        ],
      };
    }
    const apps = await ctx.apps!.list();
    const front = await ctx.context!.frontApp();
    await ctx.notify!.send("Done", "All set");
    return [{ id: "caps", title: JSON.stringify({ apps, front }) }];
  },
  commands: {
    async sync(args: readonly string[], ctx: QueryContext) {
      await ctx.updateCommandMetadata!({ subtitle: `Synced ${args[0] ?? ""}` });
      return { message: `ok:${ctx.command}:${ctx.trigger}:${args.join(",")}` };
    },
  },
};
