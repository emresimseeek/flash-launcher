import type { ActionContext, Plugin, PluginSettings, QueryAnswer, QueryContext } from "#flash";
import { failureOf, failureRow, isRetry, LIST_MEMO_MS, memo } from "#flash/helpers";
import { apiKeyCacheTag, listTailscaleDevices, type TailscaleDevice } from "./src/api.ts";
import {
  buildDeviceRows,
  deviceFilter,
  missingTailscaleKeyAnswer,
  REFRESH_ACTION_ID,
  type DeviceFilterValue,
} from "./src/rows.ts";

const SERVICE_NAME = "Tailscale";

interface TailscaleConfig {
  apiKey: string;
  tailnet: string;
}

function readConfig(settings: PluginSettings): TailscaleConfig {
  return {
    apiKey: typeof settings.apiKey === "string" ? settings.apiKey.trim() : "",
    tailnet: typeof settings.tailnet === "string" ? settings.tailnet.trim() : "",
  };
}

function parseDeviceFilter(value: string | undefined): DeviceFilterValue {
  if (value === "online" || value === "offline" || value === "exit-nodes") {
    return value;
  }
  return "all";
}

function isAbortError(error: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (error instanceof Error && error.name === "AbortError");
}

export function createTailscalePlugin(): Plugin {
  let config: TailscaleConfig = { apiKey: "", tailnet: "" };
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const devicesMemo = memo<TailscaleDevice[]>(LIST_MEMO_MS, async () => {
    return listTailscaleDevices(config.apiKey, config.tailnet, activeCtx!);
  });

  return {
    start(settings) {
      config = readConfig(settings);
      devicesMemo.clear();
    },

    settingsChanged(settings) {
      config = readConfig(settings);
      devicesMemo.clear();
    },

    async query(text, ctx): Promise<QueryAnswer> {
      if (!config.apiKey) {
        return missingTailscaleKeyAnswer();
      }
      const exitNodesCommand = ctx.command === "exit-nodes";
      const selected = parseDeviceFilter(ctx.filter);
      const filter = exitNodesCommand ? undefined : deviceFilter(selected);
      const cacheKey = `devices:${apiKeyCacheTag(config.apiKey, config.tailnet)}`;

      try {
        let devices: TailscaleDevice[] | undefined;
        const persisted = await ctx.cache.get(cacheKey);
        if (persisted) {
          try {
            const parsed = JSON.parse(persisted) as { expiresAt: number; data: TailscaleDevice[] };
            if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data)) {
              devices = parsed.data;
            }
          } catch {
            // Ignore corrupted cache entry.
          }
        }
        if (!devices) {
          activeCtx = ctx;
          devices = await devicesMemo(cacheKey);
          await ctx.cache.set(
            cacheKey,
            JSON.stringify({ expiresAt: Date.now() + LIST_MEMO_MS, data: devices }),
          );
        }

        const rows = buildDeviceRows(devices, text, selected, exitNodesCommand);
        if (rows.length === 0) {
          return {
            rows: [],
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter,
            emptyView: {
              title: exitNodesCommand
                ? "No Tailscale exit nodes found"
                : text.trim()
                  ? "No matching Tailscale devices"
                  : "No devices in this tailnet",
              description: exitNodesCommand
                ? "No machine in this tailnet currently advertises or enables a default exit route."
                : "Try another hostname, IP, OS, or tag.",
              icon: "server",
            },
          };
        }

        return {
          rows,
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      } catch (error) {
        if (isAbortError(error, ctx.signal)) {
          return { rows: [], layout: { kind: "list", splitView: true }, window: "studio", filter };
        }
        return {
          rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "token")],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      }
    },

    async action(_row, act, ctx: ActionContext) {
      if (isRetry(act) || act.id === REFRESH_ACTION_ID) {
        devicesMemo.clear();
        await ctx.cache.clear();
        return { refresh: true, message: "Refreshed Tailscale devices" };
      }
      return {};
    },
  };
}

export default createTailscalePlugin();
