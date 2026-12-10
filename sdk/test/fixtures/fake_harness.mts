// A stand-in for `flash harness` that lets the `startPlugin` tests run without the Flash CLI.
// The query text picks the behaviour, so one fixture covers replies, silence, and the request
// record states a real harness can leave behind. A plugin folder named `silent` skips the
// handshake.
import { writeFileSync } from "node:fs";
import { createInterface } from "node:readline";

const folder = process.argv[process.argv.length - 1] ?? "";
const recordFile = process.env["FLASH_HARNESS_NET_RECORD"];

function reply(message: object): void {
  process.stdout.write(JSON.stringify(message) + "\n");
}

function record(content: string): void {
  if (recordFile !== undefined) {
    writeFileSync(recordFile, content);
  }
}

if (!/[\\/]silent$/.test(folder)) {
  reply({ harness: 1, flash: "0.0.0-fake" });
}

const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line: string) => {
  const req = JSON.parse(line) as { op: string; n: number; text?: string };
  if (req.op !== "query") {
    reply({ n: req.n, error: `fake harness does not handle ${req.op}` });
    return;
  }
  switch (req.text) {
    case "hang":
      return;
    case "record-garbage":
      record("[{\"method\":");
      break;
    case "record-object":
      record("{}");
      break;
    case "record-one":
      record(
        JSON.stringify([
          {
            method: "GET",
            urlWithoutQuery: "https://example.com/a",
            headerNames: [],
            bodyBytes: 0,
            status: 200,
            denied: false,
          },
        ]),
      );
      break;
    default:
      break;
  }
  reply({ n: req.n, rows: [], ms: 0, state: "ready" });
});
rl.on("close", () => {
  process.exit(0);
});
