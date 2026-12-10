import type { ListFilter, Plugin, PluginSettings, QueryAnswer } from "#flash";
import {
  SEARCH_MIN_CHARS,
  SUGGEST_PAUSE_MS,
  failureOf,
  failureRow,
  isRetry,
  waitForTypingPause,
} from "#flash/helpers";
import { createSuggestionFetcher, resolveEngine, type SearchEngine } from "./src/engines.ts";
import { buildWebSearchRows, type OpenPreference } from "./src/rows.ts";

interface RuntimeConfig {
  engine: SearchEngine;
  suggestions: boolean;
  opensIn: OpenPreference;
}

let config: RuntimeConfig = {
  engine: "Google",
  suggestions: true,
  opensIn: "Flash",
};

const fetchCachedSuggestions = createSuggestionFetcher();

function applySettings(settings: PluginSettings): void {
  config = {
    engine: settings.engine === "DuckDuckGo" ? "DuckDuckGo" : "Google",
    suggestions: settings.suggestions !== false,
    opensIn: settings.opensIn === "Browser" ? "Browser" : "Flash",
  };
}

const ENGINE_FILTER: ListFilter = {
  placeholder: "Engine",
  style: "tabs",
  options: [
    { value: "default", title: "Default Engine" },
    { value: "Google", title: "Google" },
    { value: "DuckDuckGo", title: "DuckDuckGo" },
  ],
};

export default {
  start(settings) {
    applySettings(settings);
  },

  settingsChanged(settings) {
    applySettings(settings);
  },

  async query(text, ctx): Promise<QueryAnswer> {
    const trimmed = text.trim();
    const commandDefault =
      ctx.command === "google" ? "Google" : ctx.command === "ddg" ? "DuckDuckGo" : "default";
    const selected = ctx.filter ?? commandDefault;
    const engineChoice: SearchEngine =
      selected === "Google" || selected === "DuckDuckGo" ? selected : config.engine;
    const engine = resolveEngine(engineChoice);
    const filter: ListFilter = { ...ENGINE_FILTER, selected: selected || "default" };
    if (!trimmed) {
      return {
        rows: buildWebSearchRows("", engine, config.opensIn),
        layout: { kind: "list", splitView: true },
        filter,
      };
    }

    const immediate = buildWebSearchRows(trimmed, engine, config.opensIn);
    if (!config.suggestions || trimmed.length < SEARCH_MIN_CHARS) {
      return { rows: immediate, layout: { kind: "list", splitView: true }, filter };
    }

    try {
      await waitForTypingPause(ctx, SUGGEST_PAUSE_MS);
      const suggestions = await fetchCachedSuggestions(engine.name, trimmed, ctx);
      return {
        rows: buildWebSearchRows(trimmed, engine, config.opensIn, suggestions),
        layout: { kind: "list", splitView: true },
        filter,
      };
    } catch (err) {
      if (ctx.signal.aborted) {
        return { rows: immediate, layout: { kind: "list", splitView: true }, filter };
      }
      return {
        rows: [...immediate, failureRow(`${engine.name} suggestions`, failureOf(err))],
        layout: { kind: "list", splitView: true },
        filter,
      };
    }
  },

  action(_row, act) {
    if (isRetry(act)) return { refresh: true };
  },
} satisfies Plugin;
