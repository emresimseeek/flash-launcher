// The public types of the Flash plugin SDK. A plugin imports them with
// `import type { Plugin } from "#flash"` and ends with `export default { ... } satisfies Plugin`.
// Type imports are erased when Node strips the types, so `#flash` is only ever resolved by tsc.

export type * from "./protocol.js";
export type { PluginSettings } from "./env.js";

import type { PluginSettings } from "./env.js";
import type {
  ActionResult,
  BackdropToken,
  BlockProgress,
  EmptyView,
  InputSource,
  Layout,
  ListFilter,
  LogLevel,
  MenuBarResult,
  MenuReason,
  Os,
  Pagination,
  Recipient,
  Row,
  SubmitResult,
  SuggestItem,
  ToastStyle,
  WindowPreset,
} from "./protocol.js";

/** Any JSON value. */
export type Json = unknown;

/** A plugin's settings by key, typed from its `plugin.json` via `flash/env.d.ts`. */
export type Settings = PluginSettings;

/** Persistent key-value storage (up to 1 MiB total, 1 000 keys). */
export interface Storage {
  get(key: string): Promise<string | undefined>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
  keys(): Promise<string[]>;
}

/** Bounded LRU cache (up to 10 MiB total). */
export interface Cache {
  get(key: string): Promise<string | undefined>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
  clear(): Promise<void>;
}

/** One entry returned by `ctx.files.list`. */
export interface FileEntry {
  readonly name: string;
  readonly kind: "file" | "dir";
  readonly size: number;
}

/** Query return shape when specifying a layout, hero row, header filter, empty view, pagination, or API 1.0 visuals. */
export interface QueryAnswer {
  rows: Row[];
  layout?: Layout;
  filter?: ListFilter;
  emptyView?: EmptyView;
  pagination?: Pagination;
  /** Optional featured hero row id (supported on list, agenda, and dashboard). */
  hero?: string;
  /** Optional responsive window size preset (`default`, `studio`, or `browser`). */
  window?: WindowPreset;
  /** Optional multi-filter header groups (up to 4). */
  filters?: ListFilter[];
  /** Optional semantic atmospheric backdrop tint. */
  backdrop?: BackdropToken;
  /** Optional block-level live progress bar. */
  progress?: BlockProgress;
  /** Requests multiline query input up to 16 KiB. */
  multiline?: boolean;
}

/** Options for `ctx.toast`. */
export interface ToastOptions {
  /** Optional client id so a newer toast updates an existing toast in place. */
  readonly id?: string;
  /** Visual style (`"success"`, `"failure"`, or `"animated"`). */
  readonly style?: ToastStyle;
  /** Short heading text. */
  readonly title: string;
  /** Optional secondary line. */
  readonly message?: string;
  /** Optional semantic token icon name. */
  readonly icon?: string;
}

/** Reference to a user-picked file attachment during `submit`. */
export interface AttachmentRef {
  readonly ref: string;
  readonly name: string;
  readonly sizeBytes: number;
}

/** One part of a streamed `ctx.upload` request body. */
export type BodyPart =
  | { text: string }
  | { file: string; offset?: number; length?: number; encoding?: "raw" | "base64" };

/** One submitted form field value passed to `Plugin.submit`. */
export type FieldValue = string | number | boolean | string[] | Recipient[] | AttachmentRef[];

/** Options for `ctx.upload`, streaming mixed text and file/attachment ranges. */
export interface UploadInit {
  method?: string;
  headers?: Record<string, string>;
  parts: BodyPart[];
}

/** Live host environment snapshot delivered in `ctx.env` and `Plugin.envChanged`. */
export interface EnvInfo {
  readonly theme: "dark" | "light";
  readonly locale: string;
  readonly timezone: string;
  readonly hourCycle: "12h" | "24h";
}

/** One installed application returned by `ctx.apps.list`. */
export interface AppInfo {
  readonly id: string;
  readonly name: string;
  readonly path: string;
}

/** One indexed file or folder entry returned by `ctx.files.search`. */
export interface IndexedFileInfo {
  readonly name: string;
  readonly path: string;
  readonly kind: "file" | "dir";
  readonly sizeBytes: number;
  readonly modifiedMs: number;
}

/** Read-only handle returned by `ctx.context.fileSelection`, `ctx.files.pick`, or `ctx.context.clipboardImage`. */
export interface FileHandleInfo {
  readonly ref: string;
  readonly name: string;
  readonly sizeBytes: number;
  readonly mimeType?: string;
  readonly path?: string;
}

/** Options for `ctx.files.pick`. */
export interface FilesPickOptions {
  multiple?: boolean;
  directories?: boolean;
  extensions?: string[];
  prompt?: string;
}

/** Result of `ctx.files.pick`. */
export interface FilesPickResult {
  readonly cancelled: boolean;
  readonly files: FileHandleInfo[];
}

/** One clipboard history entry returned by `ctx.clipboard.history`. */
export interface ClipItemInfo {
  readonly id: string;
  readonly kind: string;
  readonly title: string;
  readonly text?: string;
  readonly pinned: boolean;
  readonly lastUsedMs: number;
  readonly imageRef?: string;
}

/** Frontmost application info returned by `ctx.context.frontApp`. */
export interface FrontAppInfo {
  readonly id: string;
  readonly name: string;
  readonly pid: number;
}

/** Browser tab returned by `ctx.context.frontTab` or `ctx.browsers.tabs`. */
export interface BrowserTabInfo {
  readonly id: string;
  readonly title: string;
  readonly url: string;
  readonly browser: string;
  readonly active: boolean;
}

/** Browser bookmark returned by `ctx.browsers.bookmarks`. */
export interface BrowserBookmarkInfo {
  readonly title: string;
  readonly url: string;
  readonly folder?: string;
  readonly browser: string;
}

/** Desktop window returned by `ctx.windows.list`. */
export interface WindowInfo {
  readonly id: string;
  readonly title: string;
  readonly appName: string;
  readonly appId: string;
  readonly pid: number;
  readonly focused: boolean;
  readonly minimized: boolean;
}

/** Named placement passed to `ctx.windows.place`. */
export type WindowPlacement =
  | "leftHalf"
  | "rightHalf"
  | "topHalf"
  | "bottomHalf"
  | "maximize"
  | "center"
  | "firstThird"
  | "centerThird"
  | "lastThird";

/** Currently playing media state returned by `ctx.nowPlaying.get`. */
export interface NowPlayingInfo {
  readonly title: string;
  readonly artist: string;
  readonly album: string;
  readonly appName: string;
  readonly isPlaying: boolean;
  readonly durationSec?: number;
  readonly elapsedSec?: number;
}

/** Media control command passed to `ctx.nowPlaying.command`. */
export type NowPlayingCommand = "playPause" | "next" | "previous";

/** Audio input/output device returned by `ctx.audio.list`. */
export interface AudioDeviceInfo {
  readonly id: string;
  readonly name: string;
  readonly kind: "output" | "input";
  readonly isDefault: boolean;
}

/** Scoped file access inside the plugin's own data folder (up to 50 MiB, 1 000 files) plus gated system file capabilities. */
export interface Files {
  read(path: string, opts?: { offset?: number; length?: number }): Promise<Uint8Array>;
  write(path: string, data: Uint8Array | string, opts?: { append?: boolean }): Promise<void>;
  delete(path: string): Promise<void>;
  list(dir?: string): Promise<FileEntry[]>;
  download(
    url: string,
    path: string,
    opts?: { method?: string; headers?: Record<string, string> },
  ): Promise<{ status: number; size: number }>;
  search?(query?: string, opts?: { limit?: number }): Promise<IndexedFileInfo[]>;
  pick?(opts?: FilesPickOptions): Promise<FilesPickResult>;
  trash?(ref: string): Promise<void>;
}

/** Installed applications capability (`permissions.system: ["apps"]`). */
export interface AppsApi {
  list(): Promise<AppInfo[]>;
  /** Local plugins only: box plugins have no `openWith`, and Flash refuses `apps.openWith` from them. */
  openWith?(target: string, appId: string): Promise<void>;
}

/** Clipboard history capability (`permissions.system: ["clipboard"]`). */
export interface ClipboardApi {
  history(query?: string, opts?: { limit?: number }): Promise<ClipItemInfo[]>;
}

/** Active desktop context capability (`frontApp`, `frontTab`, `fileSelection`, `clipboard`). */
export interface DesktopContextApi {
  frontApp(): Promise<FrontAppInfo | null>;
  frontTab(): Promise<BrowserTabInfo | null>;
  fileSelection(): Promise<FileHandleInfo[]>;
  clipboardImage(): Promise<FileHandleInfo | null>;
}

/** Browser tabs and bookmarks capability (`permissions.system: ["browsers"]`). */
export interface BrowsersApi {
  tabs(): Promise<BrowserTabInfo[]>;
  bookmarks(query?: string, opts?: { limit?: number }): Promise<BrowserBookmarkInfo[]>;
}

/** Window listing and placement capability (`windows` / `windowsWrite`). */
export interface WindowsApi {
  list(): Promise<WindowInfo[]>;
  place(id: string, placement: WindowPlacement): Promise<void>;
  focus(id: string): Promise<void>;
}

/** Media playback inspection and control capability (`nowPlaying` / `nowPlayingWrite`). */
export interface NowPlayingApi {
  get(): Promise<NowPlayingInfo | null>;
  command(command: NowPlayingCommand): Promise<void>;
}

/** Audio device listing and switching capability (`audio` / `audioWrite`). */
export interface AudioApi {
  list(): Promise<AudioDeviceInfo[]>;
  set(id: string, kind: "output" | "input"): Promise<void>;
}

/** Local desktop notification capability (`permissions.system: ["notify"]`, rate-limited 3/min). */
export interface NotifyApi {
  send(title: string, body?: string): Promise<void>;
}

// ── M4 Personal Data & Utility Engines (`permissions.data`) ──

export interface NoteInfo {
  readonly id: string;
  readonly title: string;
  readonly body: string;
  readonly pinned: boolean;
  readonly createdMs: number;
  readonly updatedMs: number;
}

export interface NoteSaveInput {
  readonly id?: string;
  readonly title: string;
  readonly body?: string;
  readonly pinned?: boolean;
}

export interface NotesApi {
  list(): Promise<NoteInfo[]>;
  search(query?: string, opts?: { limit?: number }): Promise<NoteInfo[]>;
  save(input: NoteSaveInput): Promise<NoteInfo>;
  delete(id: string): Promise<void>;
}

export type TaskPriority = "none" | "low" | "medium" | "high";

export interface TaskInfo {
  readonly id: string;
  readonly title: string;
  readonly notes: string;
  readonly priority: TaskPriority;
  readonly dueDate?: string;
  readonly completed: boolean;
  readonly createdMs: number;
  readonly updatedMs: number;
}

export interface TaskSaveInput {
  readonly id?: string;
  readonly title: string;
  readonly notes?: string;
  readonly priority?: TaskPriority;
  readonly dueDate?: string;
  readonly completed?: boolean;
}

export interface TasksApi {
  list(opts?: { includeCompleted?: boolean }): Promise<TaskInfo[]>;
  save(input: TaskSaveInput): Promise<TaskInfo>;
  toggle(id: string): Promise<boolean>;
  delete(id: string): Promise<void>;
}

export interface QuicklinkInfo {
  readonly id: number;
  readonly name: string;
  readonly urlTemplate: string;
}

export interface QuicklinksApi {
  list(): Promise<QuicklinkInfo[]>;
  /** Box plugins may add only `https://` templates. */
  add(name: string, urlTemplate: string): Promise<number>;
  /** Box plugins may set only `https://` templates and may not retarget a quicklink that opens with an app. */
  update(id: number, name: string, urlTemplate: string): Promise<void>;
  remove(id: number): Promise<void>;
}

export interface SnippetInfo {
  readonly id: number;
  readonly name: string;
  readonly keyword: string;
  readonly text: string;
}

export interface SnippetsApi {
  list(): Promise<SnippetInfo[]>;
  add(name: string, keyword: string, text: string): Promise<number>;
}

export type TimerEditAction = "pause" | "resume" | "stop" | "skip";

export interface TimerInfo {
  readonly id: string;
  readonly kind: "timer" | "pomodoro" | "keepAwake";
  readonly state: "running" | "paused";
  readonly title: string;
  readonly shortText: string;
  readonly remainingMs: number;
  readonly endsAtMs: number;
}

export interface TimersApi {
  list(): Promise<TimerInfo[]>;
  start(durationMs: number, label?: string): Promise<string>;
  edit(id: string, action: TimerEditAction): Promise<void>;
}

export interface CalendarSourceInfo {
  readonly id: number;
  readonly accountId: number;
  readonly name: string;
  readonly colorHex: string;
  readonly shown: boolean;
  readonly writable: boolean;
}

export interface CalendarEventInfo {
  readonly id: string;
  readonly calendarId: number;
  readonly title: string;
  readonly startMs: number;
  readonly endMs: number;
  readonly allDay: boolean;
  readonly location?: string;
  readonly joinUrl?: string;
}

export interface CalendarCreateInput {
  readonly calendarId?: number;
  readonly title: string;
  readonly startMs: number;
  readonly endMs: number;
  readonly allDay?: boolean;
  readonly location?: string;
  readonly notes?: string;
}

export interface CalendarApi {
  list(): Promise<CalendarSourceInfo[]>;
  events(opts?: { fromMs?: number; toMs?: number }): Promise<CalendarEventInfo[]>;
  create(input: CalendarCreateInput): Promise<void>;
}

export interface ReminderInfo {
  readonly id: string;
  readonly title: string;
  readonly list: string;
  readonly completed: boolean;
  readonly dueMs?: number;
}

export interface ReminderCreateInput {
  readonly title: string;
  readonly list?: string;
  readonly notes?: string;
  readonly dueMs?: number;
}

export interface RemindersApi {
  list(opts?: { includeCompleted?: boolean }): Promise<ReminderInfo[]>;
  create(input: ReminderCreateInput): Promise<string>;
}

export interface ContactInfo {
  readonly id: string;
  readonly name: string;
  readonly company?: string;
  readonly emails: string[];
  readonly phones: string[];
}

export interface ContactsApi {
  search(query?: string, opts?: { limit?: number }): Promise<ContactInfo[]>;
}

export interface ProjectInfo {
  readonly name: string;
  readonly path: string;
  readonly editor: string;
}

export interface ProjectsApi {
  list(query?: string, opts?: { limit?: number }): Promise<ProjectInfo[]>;
}

export interface GitRepoInfo {
  readonly name: string;
  readonly path: string;
  readonly branch: string;
}

export interface GitReposApi {
  list(query?: string, opts?: { limit?: number }): Promise<GitRepoInfo[]>;
}

export interface UtilQrResult {
  readonly size: number;
  readonly version: number;
  readonly modules: string;
  readonly svg: string;
}

export interface UtilRatesResult {
  readonly from: string;
  readonly to: string;
  readonly rate?: number;
  readonly source: "identity" | "ecb" | "frankfurter" | "coingecko" | "unavailable";
}

export interface UtilCalcResult {
  readonly shown?: string;
  readonly copy?: string;
}

export interface UtilTranslateResult {
  readonly text?: string;
  readonly detectedFrom?: string;
}

export interface UtilDefineResult {
  readonly definition?: string;
}

export interface UtilApi {
  qr(text: string): Promise<UtilQrResult>;
  rates(from: string, to: string): Promise<UtilRatesResult>;
  calc(expr: string): Promise<UtilCalcResult>;
  translate(text: string, to: string, from?: string): Promise<UtilTranslateResult>;
  define(word: string): Promise<UtilDefineResult>;
}

/** Invoke-time selection or clipboard-history input delivered to a plugin. */
export interface PluginInput {
  readonly source: InputSource;
  readonly text: string;
  readonly editable?: false;
}

/** Access token returned by `ctx.auth.token`. */
export interface AuthToken {
  readonly accessToken: string;
  readonly expiresAt?: number;
  readonly scopes: string[];
}

/** OAuth access token reader for plugins declaring an `oauth` block. */
export interface Auth {
  token(options?: { refresh?: boolean }): Promise<AuthToken>;
}

/** Context passed to `menuBar` and `menuAction` handlers (never carries `input`). */
export interface MenuContext {
  readonly signal: AbortSignal;
  readonly dataDir: string;
  readonly reason: MenuReason;
  log(level: LogLevel, message: string): void;
  readonly storage: Storage;
  readonly cache: Cache;
  readonly files: Files;
  readonly auth: Auth;
}

/** What a handler gets besides its arguments. */
export interface QueryContext {
  /** Aborted when Flash gives the request up: a newer text, a deadline, or a stop. */
  readonly signal: AbortSignal;
  /** The plugin's own writable folder, also its working directory. Write only here, never into the plugin's folder: a change there stops the plugin until it is installed again. */
  readonly dataDir: string;
  /** View layouts and page kinds this Flash draws. */
  readonly views: readonly string[];
  /** Action kinds this Flash performs for this plugin under its host policy. */
  readonly actions: readonly string[];
  /** Operating system this Flash runs on. */
  readonly os?: Os;
  /** Live host environment snapshot (theme, locale, timezone, hourCycle). */
  readonly env?: EnvInfo;
  /** Invoke-time selection or clipboard input when declared and allowed. */
  readonly input?: PluginInput;
  /** Declared command id when invoked for a `manifest.commands[]` entry. */
  readonly command?: string;
  /** Inline argument values passed to this command invocation (at most 3). */
  readonly arguments?: readonly string[];
  /** Invocation trigger for `noView` / scheduled command runs. */
  readonly trigger?: CommandTrigger;
  /** Selected header filter dropdown value for this query. */
  readonly filter?: string;
  /** Pagination cursor requested for this query. */
  readonly cursor?: string;
  /** Dynamic `Page::List` view id when querying a pushed dynamic list page. */
  readonly view?: string;
  /** Updates a command's live subtitle in the root launcher list. */
  updateCommandMetadata?(opts: UpdateCommandMetadataOptions): Promise<void>;
  /** Launches a command in this plugin, another plugin (`commands:launch`), or Flash. */
  launchCommand?(opts: LaunchCommandOptions): Promise<void>;
  /** Shows or updates a non-blocking in-launcher toast notification. */
  toast?(opts: ToastOptions): void;
  /** Shows a brief floating HUD pill even after the launcher hides. */
  hud?(title: string, icon?: string): void;
  /** A line for the plugin's own log, kept only while Flash's developer mode is on. */
  log(level: LogLevel, message: string): void;
  /** Publishes intermediate rows (and optional layout / rich UI metadata) for the active query before the final return. */
  update(
    rows: Row[],
    layout?: Layout,
    extras?: {
      filter?: ListFilter;
      emptyView?: EmptyView;
      pagination?: Pagination;
      hero?: string;
      window?: WindowPreset;
      filters?: ListFilter[];
      backdrop?: BackdropToken;
      progress?: BlockProgress;
      multiline?: boolean;
    },
  ): void;
  /** Persistent key-value storage for this plugin. */
  readonly storage: Storage;
  /** Bounded LRU cache for this plugin. */
  readonly cache: Cache;
  /** Scoped files inside this plugin's data folder. */
  readonly files: Files;
  /** OAuth access token reader (read-only; refresh tokens stay in Flash). */
  readonly auth: Auth;
  /** Installed apps (`permissions.system: ["apps"]`). */
  readonly apps?: AppsApi;
  /** Clipboard history (`permissions.system: ["clipboard"]`). */
  readonly clipboard?: ClipboardApi;
  /** Front app, active tab, file selection, and clipboard image handles. */
  readonly context?: DesktopContextApi;
  /** Open browser tabs and bookmarks (`permissions.system: ["browsers"]`). */
  readonly browsers?: BrowsersApi;
  /** Desktop windows (`windows` / `windowsWrite`). */
  readonly windows?: WindowsApi;
  /** Active media playback (`nowPlaying` / `nowPlayingWrite`). */
  readonly nowPlaying?: NowPlayingApi;
  /** Audio input/output devices (`audio` / `audioWrite`). */
  readonly audio?: AudioApi;
  /** Local desktop notifications (`permissions.system: ["notify"]`). */
  readonly notify?: NotifyApi;
  /** Flash local Markdown notes (`notes:read` / `notes:write`). */
  readonly notes?: NotesApi;
  /** Flash local tasks (`tasks:read` / `tasks:write`). */
  readonly tasks?: TasksApi;
  /** Flash quicklinks (`quicklinks:read` / `quicklinks:write`). */
  readonly quicklinks?: QuicklinksApi;
  /** Flash text snippets (`snippets:read` / `snippets:create`). */
  readonly snippets?: SnippetsApi;
  /** Flash timers & pomodoro (`timers:read` / `timers:write`). */
  readonly timers?: TimersApi;
  /** Connected calendars (`calendar:read` / `calendar:write`). */
  readonly calendar?: CalendarApi;
  /** OS reminders (`reminders:read` / `reminders:write`). */
  readonly reminders?: RemindersApi;
  /** OS contacts (`contacts:read`). */
  readonly contacts?: ContactsApi;
  /** Recent editor projects (`projects:read`). */
  readonly projects?: ProjectsApi;
  /** Discovered local Git repositories (`gitRepos:read`). */
  readonly gitRepos?: GitReposApi;
  /** Built-in QR, currency rates, calculator, translate, and dictionary engines (`util`). */
  readonly util?: UtilApi;
  /** Streams a mixed text/file/attachment upload request. */
  upload(url: string, init: UploadInit): Promise<Response>;
  /** Performs a streaming measured HTTPS transfer inside host bounds (`permissions.measure` required). */
  transfer(url: string, init: TransferInit): Promise<TransferResult>;
}

/** Direction of a measured HTTPS transfer (`ctx.transfer`). */
export type TransferDirection = "download" | "upload";

/** Options for `ctx.transfer`. */
export interface TransferInit {
  readonly direction: TransferDirection;
  readonly bytes: number;
  readonly maxMs: number;
}

/** Byte count and timing breakdown returned by `ctx.transfer`. */
export interface TransferResult {
  readonly status: number;
  readonly bytes: number;
  readonly firstByteMs: number;
  readonly totalMs: number;
  readonly stoppedAtMaxMs: boolean;
  readonly serverTiming?: string;
}

/** Invocation trigger for a `noView` or scheduled plugin command. */
export type CommandTrigger = "user" | "interval" | "launch";

/** Options for `ctx.updateCommandMetadata`. */
export interface UpdateCommandMetadataOptions {
  /** New live subtitle (empty string clears override and restores manifest default). */
  readonly subtitle: string;
  /** Target command id inside this plugin (defaults to active command / plugin root). */
  readonly command?: string;
}

/** Options for `ctx.launchCommand`. */
export interface LaunchCommandOptions {
  /** Target plugin id (`author/name`) or `"commands"` for a built-in command; omit for self. */
  readonly plugin?: string;
  /** Target command id. */
  readonly command: string;
  /** Optional inline argument values (at most 3). */
  readonly args?: readonly string[];
  /** Optional initial search text for `view` commands. */
  readonly text?: string;
}

/** What an action handler gets besides its arguments. */
export interface ActionContext extends QueryContext {}

/** A plugin: the default export of its main file. */
export interface Plugin {
  /** Called once before the first query. A throw stops the plugin. */
  start?(settings: PluginSettings, ctx: QueryContext): void | Promise<void>;
  /** The rows (or `{ rows, layout }`) for a text; the empty text lists what browsing shows. */
  query(text: string, ctx: QueryContext): Row[] | QueryAnswer | Promise<Row[] | QueryAnswer>;
  /** Performs a row or page's `run` action. */
  action?(
    row: { id: string; view?: string },
    act: { id: string; data?: Json },
    ctx: ActionContext,
  ): ActionResult | void | Promise<ActionResult | void>;
  /** Handles any `noView` or scheduled command invocation. */
  command?(
    id: string,
    args: readonly string[],
    ctx: ActionContext,
  ): ActionResult | void | Promise<ActionResult | void>;
  /** Per-command `noView` / scheduled handlers keyed by command id. */
  commands?: Readonly<
    Record<
      string,
      (
        args: readonly string[],
        ctx: ActionContext,
      ) => ActionResult | void | Promise<ActionResult | void>
    >
  >;
  /** Handles submission of a pushed form page. */
  submit?(
    page: { id: string },
    values: Record<string, FieldValue>,
    ctx: ActionContext,
  ): SubmitResult | void | Promise<SubmitResult | void>;
  /** Supplies live recipient suggestions for a `recipients` form field. */
  suggest?(
    page: { id: string },
    field: { id: string },
    text: string,
    ctx: QueryContext,
  ): SuggestItem[] | Promise<SuggestItem[]>;
  /** The settings changed. */
  settingsChanged?(settings: PluginSettings): void;
  /** Called when host theme, locale, timezone, or clock hour cycle changes. */
  envChanged?(env: EnvInfo): void;
  /** Answers Flash's `menuBar` request for this plugin's menu-bar / tray item. */
  menuBar?(ctx: MenuContext): MenuBarResult | Promise<MenuBarResult>;
  /** Performs a `run` action triggered from this plugin's menu-bar / tray menu. */
  menuAction?(
    act: { id: string; data?: Json },
    ctx: MenuContext,
  ): ActionResult | void | Promise<ActionResult | void>;
  /** Called before the process exits. */
  shutdown?(): void | Promise<void>;
}

/** A command-only plugin whose commands are all `noView` / `menuBar` and does not implement `query`. */
export interface CommandPlugin extends Omit<Plugin, "query"> {
  /** Optional when the plugin also declares a `view` command. */
  query?(text: string, ctx: QueryContext): Row[] | QueryAnswer | Promise<Row[] | QueryAnswer>;
}
