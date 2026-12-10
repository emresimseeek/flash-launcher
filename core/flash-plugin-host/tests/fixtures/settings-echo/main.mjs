let current = { greeting: "", mode: "short" };

export default {
  start(settings) {
    current = { ...current, ...settings };
  },
  settingsChanged(settings) {
    current = { ...current, ...settings };
  },
  query() {
    const title = `greeting: ${current.greeting ?? ""}, mode: ${current.mode ?? ""}`;
    return [
      {
        id: "echo",
        title,
        actions: [{ kind: "openSettings", title: "Configure" }],
      },
    ];
  },
};
