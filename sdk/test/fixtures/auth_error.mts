export default {
  async query(_q: string, ctx: { auth: { token: () => Promise<unknown> } }) {
    try {
      await ctx.auth.token();
      return { rows: [{ id: "ok", title: "unexpected" }] };
    } catch (err) {
      const e = err as { name?: string; code?: string; numericCode?: number };
      return {
        rows: [
          {
            id: "err",
            title: JSON.stringify({ name: e.name, code: e.code, numericCode: e.numericCode }),
          },
        ],
      };
    }
  },
};
