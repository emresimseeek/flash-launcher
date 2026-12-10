// Generic settings shape for the SDK itself; `flash sdk` writes a manifest-typed copy into each plugin's `flash/env.d.ts`.
export interface PluginSettings {
  readonly [key: string]: string | number | boolean | undefined;
}
