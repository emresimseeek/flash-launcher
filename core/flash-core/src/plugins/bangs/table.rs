//! Curated static compile-time table of `!bang` search shortcuts.
//!
//! Entries are sorted strictly in ASCII lexicographical order by `trigger`, contain no
//! duplicates, and use `https://` templates with `{query}`. Zero heap allocation.

/// One static built-in `!bang` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BangEntry {
    /// Short lowercase trigger without leading `!` (for example `"gh"`).
    pub trigger: &'static str,
    /// Human-readable service title shown in the row.
    pub title: &'static str,
    /// `https://` URL template containing `{query}`.
    pub url_template: &'static str,
    /// Included first in bare `!` autocomplete lists.
    pub featured: bool,
}

const fn bang(
    trigger: &'static str,
    title: &'static str,
    url_template: &'static str,
    featured: bool,
) -> BangEntry {
    BangEntry {
        trigger,
        title,
        url_template,
        featured,
    }
}

/// Curated built-in `!bang` shortcuts (150 entries, ASCII-sorted by `trigger`).
pub const BANGS: [BangEntry; 150] = [
    bang(
        "12ft",
        "Open Without Paywall (Archive)",
        "https://archive.today/newest/{query}",
        false,
    ),
    bang("a", "Amazon", "https://www.amazon.com/s?k={query}", false),
    bang(
        "ac",
        "AlternativeTo",
        "https://alternativeto.net/browse/search/?q={query}",
        false,
    ),
    bang(
        "ai",
        "Perplexity",
        "https://www.perplexity.ai/search?q={query}",
        false,
    ),
    bang(
        "am",
        "Apple Music",
        "https://music.apple.com/search?term={query}",
        false,
    ),
    bang(
        "amaps",
        "Apple Maps",
        "https://maps.apple.com/?q={query}",
        false,
    ),
    bang("amz", "Amazon", "https://www.amazon.com/s?k={query}", true),
    bang(
        "amztr",
        "Amazon T\u{00fc}rkiye",
        "https://www.amazon.com.tr/s?k={query}",
        false,
    ),
    bang(
        "android",
        "Android Developers",
        "https://developer.android.com/s/results?q={query}",
        false,
    ),
    bang(
        "apache",
        "Maven Central",
        "https://central.sonatype.com/search?q={query}",
        false,
    ),
    bang(
        "apple",
        "Apple Developer",
        "https://developer.apple.com/search/?q={query}",
        false,
    ),
    bang(
        "apt",
        "Ubuntu Packages",
        "https://packages.ubuntu.com/search?keywords={query}",
        false,
    ),
    bang(
        "arch",
        "ArchWiki",
        "https://wiki.archlinux.org/index.php?search={query}",
        false,
    ),
    bang(
        "archive",
        "Open Without Paywall",
        "https://archive.today/newest/{query}",
        true,
    ),
    bang(
        "arxiv",
        "arXiv",
        "https://arxiv.org/search/?query={query}&searchtype=all",
        false,
    ),
    bang(
        "aur",
        "Arch User Repository",
        "https://aur.archlinux.org/packages?K={query}",
        false,
    ),
    bang(
        "aws",
        "AWS Documentation",
        "https://docs.aws.amazon.com/search/doc-search.html?searchPath=documentation&searchQuery={query}",
        false,
    ),
    bang(
        "azure",
        "Microsoft Learn Azure",
        "https://learn.microsoft.com/en-us/search/?terms={query}&scope=Azure",
        false,
    ),
    bang(
        "baidu",
        "Baidu",
        "https://www.baidu.com/s?wd={query}",
        false,
    ),
    bang(
        "bc",
        "Bandcamp",
        "https://bandcamp.com/search?q={query}",
        false,
    ),
    bang(
        "bing",
        "Bing",
        "https://www.bing.com/search?q={query}",
        false,
    ),
    bang(
        "book",
        "Open Library",
        "https://openlibrary.org/search?q={query}",
        false,
    ),
    bang(
        "brave",
        "Brave Search",
        "https://search.brave.com/search?q={query}",
        false,
    ),
    bang(
        "brew",
        "Homebrew Formulae",
        "https://formulae.brew.sh/formula/{query}",
        false,
    ),
    bang(
        "bsky",
        "Bluesky",
        "https://bsky.app/search?q={query}",
        false,
    ),
    bang("bun", "Bun Docs", "https://bun.sh/docs?q={query}", false),
    bang(
        "caniuse",
        "Can I use",
        "https://caniuse.com/?search={query}",
        false,
    ),
    bang(
        "cf",
        "Cloudflare Docs",
        "https://developers.cloudflare.com/search/?q={query}",
        false,
    ),
    bang("cheat", "cheat.sh", "https://cheat.sh/{query}", false),
    bang(
        "choco",
        "Chocolatey",
        "https://community.chocolatey.org/packages?q={query}",
        false,
    ),
    bang(
        "claude",
        "Anthropic Docs",
        "https://docs.anthropic.com/en/search?q={query}",
        false,
    ),
    bang(
        "cmake",
        "CMake Docs",
        "https://cmake.org/cmake/help/latest/search.html?q={query}",
        false,
    ),
    bang(
        "cpp",
        "cppreference",
        "https://en.cppreference.com/mwiki/index.php?search={query}",
        false,
    ),
    bang(
        "crates",
        "crates.io",
        "https://crates.io/search?q={query}",
        true,
    ),
    bang(
        "css",
        "CSS-Tricks",
        "https://css-tricks.com/?s={query}",
        false,
    ),
    bang(
        "cve",
        "NVD CVE",
        "https://nvd.nist.gov/vuln/search/results?query={query}",
        false,
    ),
    bang(
        "dart",
        "pub.dev",
        "https://pub.dev/packages?q={query}",
        false,
    ),
    bang(
        "ddg",
        "DuckDuckGo",
        "https://duckduckgo.com/?q={query}",
        true,
    ),
    bang(
        "de",
        "Translate to German",
        "https://translate.google.com/?sl=auto&tl=de&text={query}",
        false,
    ),
    bang(
        "deb",
        "Debian Packages",
        "https://packages.debian.org/search?keywords={query}",
        false,
    ),
    bang(
        "deepl",
        "DeepL",
        "https://www.deepl.com/translator#auto/en/{query}",
        false,
    ),
    bang(
        "deno",
        "Deno Docs",
        "https://docs.deno.com/runtime/manual/?q={query}",
        false,
    ),
    bang(
        "dict",
        "Merriam-Webster",
        "https://www.merriam-webster.com/dictionary/{query}",
        false,
    ),
    bang(
        "docker",
        "Docker Hub",
        "https://hub.docker.com/search?q={query}",
        false,
    ),
    bang(
        "docs",
        "docs.rs",
        "https://docs.rs/releases/search?query={query}",
        true,
    ),
    bang(
        "doi",
        "CrossRef DOI",
        "https://search.crossref.org/?q={query}",
        false,
    ),
    bang(
        "domain",
        "ICANN Lookup",
        "https://lookup.icann.org/en/lookup?name={query}",
        false,
    ),
    bang(
        "dotnet",
        ".NET API Browser",
        "https://learn.microsoft.com/en-us/dotnet/api/?term={query}",
        false,
    ),
    bang(
        "ebay",
        "eBay",
        "https://www.ebay.com/sch/i.html?_nkw={query}",
        false,
    ),
    bang(
        "ecosia",
        "Ecosia",
        "https://www.ecosia.org/search?q={query}",
        false,
    ),
    bang(
        "elixir",
        "Hex.pm",
        "https://hex.pm/packages?search={query}",
        false,
    ),
    bang(
        "emoji",
        "Emojipedia",
        "https://emojipedia.org/search?q={query}",
        false,
    ),
    bang(
        "en",
        "Translate to English",
        "https://translate.google.com/?sl=auto&tl=en&text={query}",
        true,
    ),
    bang(
        "es",
        "Translate to Spanish",
        "https://translate.google.com/?sl=auto&tl=es&text={query}",
        false,
    ),
    bang(
        "fedora",
        "Fedora Packages",
        "https://packages.fedoraproject.org/search?query={query}",
        false,
    ),
    bang(
        "figma",
        "Figma Community",
        "https://www.figma.com/community/search?query={query}",
        false,
    ),
    bang(
        "font",
        "Google Fonts",
        "https://fonts.google.com/?query={query}",
        false,
    ),
    bang(
        "fr",
        "Translate to French",
        "https://translate.google.com/?sl=auto&tl=fr&text={query}",
        false,
    ),
    bang(
        "freedium",
        "Open Without Paywall (Archive)",
        "https://archive.today/newest/{query}",
        false,
    ),
    bang(
        "g",
        "Google",
        "https://www.google.com/search?q={query}",
        true,
    ),
    bang(
        "gcp",
        "Google Cloud",
        "https://cloud.google.com/s/results?q={query}",
        false,
    ),
    bang(
        "gems",
        "RubyGems",
        "https://rubygems.org/search?query={query}",
        false,
    ),
    bang(
        "genius",
        "Genius Lyrics",
        "https://genius.com/search?q={query}",
        false,
    ),
    bang("gh", "GitHub", "https://github.com/search?q={query}", true),
    bang(
        "ghc",
        "GitHub Code",
        "https://github.com/search?type=code&q={query}",
        false,
    ),
    bang(
        "ghi",
        "GitHub Issues",
        "https://github.com/search?type=issues&q={query}",
        false,
    ),
    bang(
        "ghr",
        "GitHub Repositories",
        "https://github.com/search?type=repositories&q={query}",
        false,
    ),
    bang(
        "ghu",
        "GitHub Users",
        "https://github.com/search?type=users&q={query}",
        false,
    ),
    bang("gif", "GIPHY", "https://giphy.com/search/{query}", false),
    bang(
        "git",
        "Git Docs",
        "https://git-scm.com/search/results?search={query}",
        false,
    ),
    bang(
        "gl",
        "GitLab",
        "https://gitlab.com/search?search={query}",
        false,
    ),
    bang(
        "go",
        "Go Packages",
        "https://pkg.go.dev/search?q={query}",
        false,
    ),
    bang(
        "godot",
        "Godot Docs",
        "https://docs.godotengine.org/en/stable/search.html?q={query}",
        false,
    ),
    bang(
        "gr",
        "Goodreads",
        "https://www.goodreads.com/search?q={query}",
        false,
    ),
    bang(
        "grep",
        "grep.app",
        "https://grep.app/search?q={query}",
        false,
    ),
    bang(
        "haskell",
        "Hoogle",
        "https://hoogle.haskell.org/?hoogle={query}",
        false,
    ),
    bang(
        "helm",
        "Artifact Hub",
        "https://artifacthub.io/packages/search?ts_query_web={query}",
        false,
    ),
    bang(
        "hf",
        "Hugging Face",
        "https://huggingface.co/search/full-text?q={query}",
        false,
    ),
    bang(
        "hn",
        "Hacker News",
        "https://hn.algolia.com/?q={query}",
        true,
    ),
    bang(
        "homebrew",
        "Homebrew Formulae",
        "https://formulae.brew.sh/formula/{query}",
        false,
    ),
    bang(
        "http",
        "HTTP Statuses (MDN)",
        "https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/{query}",
        false,
    ),
    bang(
        "icons",
        "Lucide Icons",
        "https://lucide.dev/icons/?search={query}",
        false,
    ),
    bang(
        "imdb",
        "IMDb",
        "https://www.imdb.com/find/?q={query}",
        false,
    ),
    bang(
        "img",
        "Google Images",
        "https://www.google.com/search?tbm=isch&q={query}",
        false,
    ),
    bang("ja", "Jisho", "https://jisho.org/search/{query}", false),
    bang(
        "jira",
        "Atlassian Support",
        "https://support.atlassian.com/search/?query={query}",
        false,
    ),
    bang(
        "json",
        "JSON Schema",
        "https://json-schema.org/search?q={query}",
        false,
    ),
    bang(
        "k8s",
        "Kubernetes Docs",
        "https://kubernetes.io/search/?q={query}",
        false,
    ),
    bang(
        "kaggle",
        "Kaggle",
        "https://www.kaggle.com/search?q={query}",
        false,
    ),
    bang("kagi", "Kagi", "https://kagi.com/search?q={query}", false),
    bang(
        "kotlin",
        "Kotlin Docs",
        "https://kotlinlang.org/docs/home.html?s=full&q={query}",
        false,
    ),
    bang(
        "lb",
        "Letterboxd",
        "https://letterboxd.com/search/{query}/",
        false,
    ),
    bang(
        "li",
        "LinkedIn",
        "https://www.linkedin.com/search/results/all/?keywords={query}",
        false,
    ),
    bang(
        "linear",
        "Linear Docs",
        "https://linear.app/docs/search?q={query}",
        false,
    ),
    bang(
        "lobsters",
        "Lobsters",
        "https://lobste.rs/search?q={query}",
        false,
    ),
    bang(
        "mac",
        "MacUpdate",
        "https://www.macupdate.com/find/mac/{query}",
        false,
    ),
    bang(
        "man",
        "Debian Manpages",
        "https://manpages.debian.org/jump?q={query}",
        false,
    ),
    bang(
        "maps",
        "Google Maps",
        "https://www.google.com/maps/search/{query}",
        true,
    ),
    bang(
        "mdn",
        "MDN Web Docs",
        "https://developer.mozilla.org/en-US/search?q={query}",
        true,
    ),
    bang(
        "mvn",
        "Maven Central",
        "https://central.sonatype.com/search?q={query}",
        false,
    ),
    bang(
        "news",
        "Google News",
        "https://news.google.com/search?q={query}",
        false,
    ),
    bang(
        "nix",
        "NixOS Packages",
        "https://search.nixos.org/packages?query={query}",
        false,
    ),
    bang(
        "notion",
        "Notion Help",
        "https://www.notion.so/help/search?q={query}",
        false,
    ),
    bang("npm", "npm", "https://www.npmjs.com/search?q={query}", true),
    bang(
        "nuget",
        "NuGet",
        "https://www.nuget.org/packages?q={query}",
        false,
    ),
    bang(
        "osm",
        "OpenStreetMap",
        "https://www.openstreetmap.org/search?query={query}",
        false,
    ),
    bang(
        "packagist",
        "Packagist",
        "https://packagist.org/?query={query}",
        false,
    ),
    bang(
        "pdf",
        "PDF Search (Google)",
        "https://www.google.com/search?q=filetype%3Apdf+{query}",
        false,
    ),
    bang(
        "php",
        "PHP Manual",
        "https://www.php.net/manual-lookup.php?pattern={query}",
        false,
    ),
    bang(
        "pin",
        "Pinterest",
        "https://www.pinterest.com/search/pins/?q={query}",
        false,
    ),
    bang(
        "postgres",
        "PostgreSQL Docs",
        "https://www.postgresql.org/search/?q={query}",
        false,
    ),
    bang(
        "py",
        "Python Docs",
        "https://docs.python.org/3/search.html?q={query}",
        false,
    ),
    bang("pypi", "PyPI", "https://pypi.org/search/?q={query}", false),
    bang("qwant", "Qwant", "https://www.qwant.com/?q={query}", false),
    bang(
        "reddit",
        "Reddit",
        "https://www.reddit.com/search/?q={query}",
        true,
    ),
    bang(
        "regex",
        "regex101",
        "https://regex101.com/?regex={query}",
        false,
    ),
    bang(
        "rfc",
        "IETF Datatracker",
        "https://datatracker.ietf.org/doc/search?name={query}",
        false,
    ),
    bang(
        "rt",
        "Rotten Tomatoes",
        "https://www.rottentomatoes.com/search?search={query}",
        false,
    ),
    bang(
        "rust",
        "Rust Std Docs",
        "https://doc.rust-lang.org/std/?search={query}",
        false,
    ),
    bang(
        "scholar",
        "Google Scholar",
        "https://scholar.google.com/scholar?q={query}",
        false,
    ),
    bang(
        "so",
        "Stack Overflow",
        "https://stackoverflow.com/search?q={query}",
        true,
    ),
    bang(
        "spotify",
        "Spotify",
        "https://open.spotify.com/search/{query}",
        false,
    ),
    bang(
        "sqlite",
        "SQLite Search",
        "https://www.sqlite.org/search?s=d&q={query}",
        false,
    ),
    bang(
        "startpage",
        "Startpage",
        "https://www.startpage.com/do/search?query={query}",
        false,
    ),
    bang(
        "steam",
        "Steam",
        "https://store.steampowered.com/search/?term={query}",
        false,
    ),
    bang(
        "stripe",
        "Stripe Docs",
        "https://docs.stripe.com/search?q={query}",
        false,
    ),
    bang(
        "swift",
        "Swift Package Index",
        "https://swiftpackageindex.com/search?query={query}",
        false,
    ),
    bang(
        "syn",
        "Thesaurus.com",
        "https://www.thesaurus.com/browse/{query}",
        false,
    ),
    bang(
        "tailwind",
        "Tailwind CSS",
        "https://tailwindcss.com/docs?q={query}",
        false,
    ),
    bang(
        "tdk",
        "TDK S\u{00f6}zl\u{00fc}k",
        "https://sozluk.gov.tr/?ara={query}",
        false,
    ),
    bang(
        "tf",
        "Terraform Registry",
        "https://registry.terraform.io/search/modules?q={query}",
        false,
    ),
    bang(
        "tmdb",
        "TMDB",
        "https://www.themoviedb.org/search?query={query}",
        false,
    ),
    bang(
        "tr",
        "Translate to Turkish",
        "https://translate.google.com/?sl=auto&tl=tr&text={query}",
        true,
    ),
    bang(
        "tureng",
        "Tureng",
        "https://tureng.com/en/turkish-english/{query}",
        false,
    ),
    bang(
        "twitch",
        "Twitch",
        "https://www.twitch.tv/search?term={query}",
        false,
    ),
    bang(
        "ud",
        "Urban Dictionary",
        "https://www.urbandictionary.com/define.php?term={query}",
        false,
    ),
    bang(
        "unicode",
        "Compart Unicode",
        "https://www.compart.com/en/unicode/search?q={query}",
        false,
    ),
    bang(
        "vercel",
        "Vercel Docs",
        "https://vercel.com/docs?q={query}",
        false,
    ),
    bang(
        "vimeo",
        "Vimeo",
        "https://vimeo.com/search?q={query}",
        false,
    ),
    bang(
        "w",
        "Wikipedia",
        "https://en.wikipedia.org/w/index.php?search={query}",
        true,
    ),
    bang(
        "wayback",
        "Wayback Machine",
        "https://web.archive.org/web/*/{query}",
        false,
    ),
    bang(
        "wiki",
        "Wikipedia",
        "https://en.wikipedia.org/w/index.php?search={query}",
        false,
    ),
    bang(
        "wikt",
        "Wiktionary",
        "https://en.wiktionary.org/w/index.php?search={query}",
        false,
    ),
    bang(
        "winget",
        "winget.run",
        "https://winget.run/search?query={query}",
        false,
    ),
    bang(
        "wolfram",
        "Wolfram|Alpha",
        "https://www.wolframalpha.com/input?i={query}",
        false,
    ),
    bang("wtr", "wttr.in Weather", "https://wttr.in/{query}", false),
    bang(
        "wtrwiki",
        "Vikipedi",
        "https://tr.wikipedia.org/w/index.php?search={query}",
        false,
    ),
    bang("x", "X", "https://x.com/search?q={query}", false),
    bang(
        "yandex",
        "Yandex",
        "https://yandex.com/search/?text={query}",
        false,
    ),
    bang(
        "yt",
        "YouTube",
        "https://www.youtube.com/results?search_query={query}",
        true,
    ),
];

/// Binary-searches [`BANGS`] by case-insensitive ASCII `trigger`.
#[must_use]
pub(super) fn find_exact(trigger: &str) -> Option<(usize, &'static BangEntry)> {
    BANGS
        .binary_search_by(|entry| cmp_ascii_lower(entry.trigger, trigger))
        .ok()
        .map(|i| (i, &BANGS[i]))
}

fn cmp_ascii_lower(sorted_lower: &str, query: &str) -> std::cmp::Ordering {
    for (a, b) in sorted_lower.bytes().zip(query.bytes()) {
        match a.cmp(&b.to_ascii_lowercase()) {
            std::cmp::Ordering::Equal => {}
            ord => return ord,
        }
    }
    sorted_lower.len().cmp(&query.len())
}
