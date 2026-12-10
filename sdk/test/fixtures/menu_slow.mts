export default {
  query: () => [],
  async menuBar() {
    await new Promise((resolve) => setTimeout(resolve, 60));
    return { title: "Slow", items: [{ id: "ok", title: "Ready" }] };
  },
};
