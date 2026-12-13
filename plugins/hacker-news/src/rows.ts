import type { Action, ListFilter, Row, RowBadge } from "#flash";
import { foldForMatch, markdownFromPlainText } from "#flash/helpers";
import type { HnFeedKind, HnSearchSort, HnStory } from "./api.ts";

export const REFRESH_ACTION_ID = "refresh-hn";

export function feedFilter(selected: HnFeedKind): ListFilter {
  return {
    placeholder: "Feed",
    style: "tabs",
    selected,
    options: [
      { value: "top", title: "Top" },
      { value: "new", title: "Newest" },
      { value: "best", title: "Best" },
      { value: "ask", title: "Ask HN" },
      { value: "show", title: "Show HN" },
    ],
  };
}

export function sortFilter(selected: HnSearchSort): ListFilter {
  return {
    placeholder: "Sort",
    style: "tabs",
    selected,
    options: [
      { value: "relevance", title: "Relevance" },
      { value: "date", title: "Most Recent" },
    ],
  };
}

function formatAge(createdAtMs: number): string {
  if (!createdAtMs) return "";
  return new Date(createdAtMs).toISOString().slice(0, 16).replace("T", " ") + " UTC";
}

export function buildHnStoryRows(
  stories: readonly HnStory[],
  query: string,
  sectionTitle: string,
  filterLocally: boolean,
): Row[] {
  const folded = filterLocally ? foldForMatch(query.trim()) : "";
  const visible = folded
    ? stories.filter((s) => foldForMatch(`${s.title} ${s.host} ${s.author}`).includes(folded))
    : stories;

  return visible.map((story): Row => {
    const badges: RowBadge[] = [];
    if (story.title.startsWith("Ask HN:")) {
      badges.push({ text: "Ask HN", tone: "purple" });
    } else if (story.title.startsWith("Show HN:")) {
      badges.push({ text: "Show HN", tone: "success" });
    }
    if (story.points >= 200) {
      badges.push({ text: "Trending", tone: "orange" });
    }

    const posted = formatAge(story.createdAtMs);
    const mdLink = `[${story.title}](${story.url})`;
    const isExternal = story.url !== story.hnUrl;

    const actions: Action[] = [
      {
        kind: "openUrl",
        title: isExternal ? "Open Article" : "Open HN Discussion",
        url: story.url,
        target: "browser",
        icon: "link",
      },
      {
        kind: "openUrl",
        title: "Open HN Comments",
        url: story.hnUrl,
        target: "browser",
        icon: "message",
      },
      { kind: "copyText", title: "Copy Article URL", text: story.url, icon: "copy" },
      { kind: "copyText", title: "Copy HN Link", text: story.hnUrl, icon: "link" },
      { kind: "copyText", title: "Copy Markdown Link", text: mdLink, icon: "code" },
      { kind: "pasteText", title: "Paste Article URL", text: story.url, icon: "doc" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Feed", icon: "refresh" },
    ];

    const summaryLine = [
      `**${markdownFromPlainText(story.host)}**`,
      `by ${markdownFromPlainText(story.author)}`,
      `${story.points} pts`,
      `${story.comments} comments`,
    ].join(" · ");

    const linksLine = isExternal
      ? `[Open Article](${story.url}) · [HN Discussion](${story.hnUrl})`
      : `[Open HN Discussion](${story.hnUrl})`;

    const mdLines = [
      `### ${markdownFromPlainText(story.title)}`,
      summaryLine,
      story.textSnippet ? markdownFromPlainText(story.textSnippet) : "",
      linksLine,
    ].filter(Boolean);

    return {
      id: `hn:${story.id}`,
      title: story.title,
      subtitle: `${story.host} · by ${story.author}`,
      accessory: `${story.points} pts · ${story.comments} cmt`,
      section: sectionTitle,
      icon: "globe",
      ...(badges.length > 0 ? { badges } : {}),
      detail: {
        markdown: mdLines.join("\n\n"),
        metadata: [
          { label: "Points", text: String(story.points) },
          { label: "Comments", text: String(story.comments) },
          { label: "Author", text: story.author },
          { label: "Domain", text: story.host },
          ...(posted ? [{ label: "Posted", text: posted }] : []),
          { label: "Article", text: story.host, url: story.url },
          { label: "Discussion", text: `HN #${story.id}`, url: story.hnUrl },
        ],
      },
      actions,
    };
  });
}
