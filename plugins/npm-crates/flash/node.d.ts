// The few Node.js APIs the runner, its tests, the test harness, and the host's fixture plugins
// use, declared by hand so the SDK checks need no type package. Web APIs (console, timers,
// AbortController, AbortSignal, DOMException, fetch, crypto, URL) come from TypeScript's own dom
// library. Only what is used is declared; a new use adds its line here.

interface NodeReadable {
  on(event: "data", listener: (chunk: Uint8Array) => void): this;
  on(event: "end" | "close", listener: () => void): this;
  setEncoding(encoding: "utf8"): this;
}

interface NodeWritable {
  write(chunk: string | Uint8Array, callback?: (error?: Error | null) => void): boolean;
  end(callback?: () => void): this;
  on(event: "error", listener: (error: Error) => void): this;
}

interface NodeProcess {
  readonly argv: string[];
  readonly env: { [key: string]: string | undefined };
  readonly execPath: string;
  readonly pid: number;
  readonly ppid: number;
  readonly platform: string;
  readonly stdin: NodeReadable;
  readonly stdout: NodeWritable;
  readonly stderr: NodeWritable;
  exitCode: number | undefined;
  cwd(): string;
  chdir(directory: string): void;
  exit(code?: number): never;
  kill(pid: number, signal?: number | string): true;
  on(event: "uncaughtException" | "unhandledRejection", listener: (error: unknown) => void): this;
}

declare var process: NodeProcess;

declare module "node:console" {
  export class Console {
    constructor(options: { stdout: NodeWritable; stderr?: NodeWritable });
  }
}

declare module "node:readline" {
  export interface Interface {
    on(event: "line", listener: (line: string) => void): this;
    on(event: "close", listener: () => void): this;
    close(): void;
  }
  export function createInterface(options: { input: NodeReadable; crlfDelay?: number }): Interface;
}

declare module "node:url" {
  export function pathToFileURL(path: string): URL;
  export function fileURLToPath(url: string | URL): string;
}

declare module "node:path" {
  export function join(...parts: string[]): string;
  export function dirname(path: string): string;
  export function resolve(...parts: string[]): string;
}

declare module "node:fs" {
  export function mkdtempSync(prefix: string): string;
  export function readFileSync(path: string, encoding: "utf8"): string;
  export function writeFileSync(path: string, data: string): void;
  export function writeSync(fd: number, data: string): number;
  export function rmSync(path: string, options?: { recursive?: boolean; force?: boolean }): void;
  export function existsSync(path: string): boolean;
}

declare module "node:os" {
  export function tmpdir(): string;
}

declare module "node:child_process" {
  export interface ChildProcess {
    readonly pid?: number;
    readonly stdin: NodeWritable;
    readonly stdout: NodeReadable;
    readonly stderr: NodeReadable;
    exitCode: number | null;
    on(event: "exit" | "close", listener: (code: number | null, signal: string | null) => void): this;
    on(event: "error", listener: (error: Error) => void): this;
    kill(signal?: string): boolean;
    unref(): void;
  }
  export function spawn(
    command: string,
    args: string[],
    options?: {
      cwd?: string;
      stdio?: ("pipe" | "ignore" | "inherit")[];
      detached?: boolean;
      env?: { [key: string]: string | undefined };
    },
  ): ChildProcess;
}

declare module "node:test" {
  export interface MockTimers {
    enable(options?: { apis?: ("setTimeout" | "setInterval" | "setImmediate" | "Date")[] }): void;
    tick(milliseconds: number): void;
    reset(): void;
  }
  export const mock: {
    readonly timers: MockTimers;
  };
  export function test(
    name: string,
    options: { timeout?: number },
    fn: () => void | Promise<void>,
  ): Promise<void>;
  export function test(name: string, fn: () => void | Promise<void>): Promise<void>;
  export function after(fn: () => void | Promise<void>): void;
}

declare module "node:assert/strict" {
  interface Assert {
    (value: unknown, message?: string): asserts value;
    equal(actual: unknown, expected: unknown, message?: string): void;
    notEqual(actual: unknown, expected: unknown, message?: string): void;
    deepEqual(actual: unknown, expected: unknown, message?: string): void;
    notDeepEqual(actual: unknown, expected: unknown, message?: string): void;
    ok(value: unknown, message?: string): asserts value;
    match(value: string, pattern: RegExp, message?: string): void;
    throws(
      block: () => unknown,
      error?: RegExp | ((err: unknown) => boolean),
      message?: string,
    ): void;
    rejects(
      block: (() => Promise<unknown>) | Promise<unknown>,
      error?: RegExp | ((err: unknown) => boolean),
      message?: string,
    ): Promise<void>;
  }
  const assert: Assert;
  export default assert;
}
