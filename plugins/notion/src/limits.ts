// Service constants and limits for the Notion REST API.

/** Base URL for all Notion v1 REST endpoints. */
export const NOTION_API_BASE = "https://api.notion.com/v1";

/** Display name used in shared failure rows. */
export const SERVICE_NAME = "Notion";

/** Required Notion REST API version supporting data sources and Markdown v2. */
export const NOTION_VERSION = "2026-03-11";

/** One screen of search matches; keeps response payloads compact per Notion's search guide. */
export const SEARCH_PAGE_SIZE = 20;

/** One screen of recently edited pages and databases. */
export const RECENT_PAGE_SIZE = 20;

/** Preview document byte limit (256 KiB, one quarter of Flash's 1 MiB document cap). */
export const PREVIEW_MARKDOWN_BYTES = 262_144;

/** Maximum title length in the New Page form. */
export const PAGE_TITLE_MAX_CHARS = 1024;

/** Standard read timeout matching `fetchJson`'s 8 s budget inside Flash's 10 s loading cap. */
export const READ_TIMEOUT_MS = 8_000;
