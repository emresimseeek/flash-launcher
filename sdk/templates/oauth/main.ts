import type { Plugin, Row } from "#flash";
import { errorRow, fetchJson } from "#flash/helpers";

interface ProfileResponse {
  name?: string;
  handle?: string;
  url?: string;
}

export default {
  async query(text, ctx) {
    let accessToken: string;
    try {
      const token = await ctx.auth.token();
      accessToken = token.accessToken;
    } catch {
      return [
        {
          id: "sign-in-hint",
          title: "Sign in to {{name}}",
          subtitle: "Connect your account in Flash Settings -> Plugins",
          actions: [],
        },
      ];
    }

    try {
      const q = text.trim();
      const url = `https://api.example.com/v1/profile?q=${encodeURIComponent(q)}`;
      const profile = await fetchJson<ProfileResponse>(url, {
        signal: ctx.signal,
        headers: { Authorization: `Bearer ${accessToken}` },
      });
      const title = profile.name ?? "{{name}}";
      const rows: Row[] = [
        {
          id: "profile",
          title,
          subtitle: profile.handle ? `@${profile.handle}` : "Connected",
          actions: profile.url
            ? [{ kind: "openUrl", title: "Open Profile", url: profile.url }]
            : [{ kind: "copyText", title: "Copy Name", text: title }],
        },
      ];
      return rows;
    } catch (err) {
      return [errorRow(err, "Request failed")];
    }
  },
} satisfies Plugin;
