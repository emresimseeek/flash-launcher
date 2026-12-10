let current: Record<string, unknown> = {};

export default {
  start(settings: Record<string, unknown>) {
    current = settings;
  },
  settingsChanged(settings: Record<string, unknown>) {
    if (settings.throwNow === true) {
      throw new Error("settings handler blew up");
    }
    current = settings;
  },
  query() {
    return [{ id: "s1", title: JSON.stringify(current) }];
  },
};
