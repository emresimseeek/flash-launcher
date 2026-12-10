// A runner test plugin: each text selects a behaviour.
import type { Plugin } from "../../types/index.js";

let timer: ReturnType<typeof setInterval> | undefined;

function waitForAbort(signal: AbortSignal, ms: number): Promise<void> {
  return new Promise((resolve, reject) => {
    const done = setTimeout(resolve, ms);
    signal.addEventListener("abort", () => {
      clearTimeout(done);
      reject(new Error("aborted"));
    });
  });
}

export default {
  start(settings) {
    // An open handle that would keep a process alive; the runner must still exit at once.
    timer = setInterval(() => {}, 60_000);
    if (settings.fail === true) {
      throw new Error("start failed");
    }
  },
  async query(text, ctx) {
    if (text === "throw") {
      throw new Error("boom");
    }
    if (text === "longmsg") {
      throw new Error("x".repeat(1023) + "\u{1F600}");
    }
    if (text === "evil") {
      // A thrown value that even String() cannot turn into text.
      throw {
        toString() {
          throw new Error("no text");
        },
      };
    }
    if (text === "slow") {
      await waitForAbort(ctx.signal, 5_000);
    }
    if (text === "late") {
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
    if (text === "noise") {
      console.log("log noise");
      console.error("error noise");
      console.info({ an: "object" });
      process.stdout.write("direct stdout noise\n");
      ctx.log("warn", "a log line");
    }
    if (text === "bigint") {
      return [{ id: "b", title: String(1n), accessory: 1n as unknown as string }];
    }
    return [{ id: "r1", title: `you typed ${text}` }];
  },
  action(row, act) {
    if (act.id === "throw") {
      throw new Error("action failed");
    }
    return { then: { kind: "copyText", text: `${row.id}:${act.id}` }, refresh: true };
  },
  shutdown() {
    clearInterval(timer);
  },
} satisfies Plugin;
