namespace Flash.Kit.Browser;

/// <summary>Parsed <c>ext_focus\n&lt;browser&gt;\n&lt;windowId&gt;\n&lt;tabId&gt;\n&lt;url&gt;</c> payload sent by the core when activating a Root Search browser tab.</summary>
/// <param name="Browser">Browser identifier reported by the extension (e.g., <c>"chrome"</c>, <c>"edge"</c>, <c>"firefox"</c>).</param>
/// <param name="WindowId">Browser extension window id.</param>
/// <param name="TabId">Browser extension tab id.</param>
/// <param name="Url">Tab URL (kept for diagnostics/matching; never double-opened on <c>ext_focus</c>).</param>
public sealed record ExtFocusTarget(string Browser, string WindowId, string TabId, string Url);

/// <summary>
/// Helpers for handling <c>Action::BrowserTab</c> payloads from Root Search browser tabs without double-opening URLs.
/// </summary>
public static class BrowserTabFocus
{
    /// <summary>Prefix emitted by Rust core's <c>BrowserTabsPlugin</c> after sending <c>focus_tab</c> to the extension.</summary>
    public const string ExtFocusPrefix = "ext_focus\n";

    /// <summary>Parses an <c>ext_focus\n&lt;browser&gt;\n&lt;windowId&gt;\n&lt;tabId&gt;\n&lt;url&gt;</c> payload.</summary>
    public static bool TryParseExtFocus(string? payload, out ExtFocusTarget target)
    {
        if (string.IsNullOrEmpty(payload) || !payload.StartsWith(ExtFocusPrefix, StringComparison.Ordinal))
        {
            target = new ExtFocusTarget("", "", "", "");
            return false;
        }
        var parts = payload.Split('\n', 5);
        var browser = parts.Length > 1 ? parts[1].Trim() : "";
        var windowId = parts.Length > 2 ? parts[2].Trim() : "";
        var tabId = parts.Length > 3 ? parts[3].Trim() : "";
        var url = parts.Length > 4 ? parts[4].Trim() : "";
        target = new ExtFocusTarget(browser, windowId, tabId, url);
        return browser.Length > 0;
    }

    /// <summary>Candidate Windows executable / process names for a browser identifier.</summary>
    public static IReadOnlyList<string> CandidateProcesses(string browser)
    {
        var key = browser.Trim().ToLowerInvariant();
        if (key.Contains("edge", StringComparison.Ordinal))
        {
            return ["msedge.exe", "msedge"];
        }
        if (key.Contains("brave", StringComparison.Ordinal))
        {
            return ["brave.exe", "brave"];
        }
        if (key.Contains("firefox", StringComparison.Ordinal))
        {
            return ["firefox.exe", "firefox"];
        }
        if (key.Contains("zen", StringComparison.Ordinal))
        {
            return ["zen.exe", "zen"];
        }
        if (key.Contains("arc", StringComparison.Ordinal))
        {
            return ["arc.exe", "arc"];
        }
        if (key.Contains("vivaldi", StringComparison.Ordinal))
        {
            return ["vivaldi.exe", "vivaldi"];
        }
        if (key.Contains("opera", StringComparison.Ordinal))
        {
            return ["opera.exe", "opera"];
        }
        if (key.Contains("chromium", StringComparison.Ordinal))
        {
            return ["chromium.exe", "chrome.exe", "chromium", "chrome"];
        }
        if (key.Contains("chrome", StringComparison.Ordinal))
        {
            return ["chrome.exe", "chrome"];
        }
        return key.Length > 0 ? [$"{key}.exe", key] : [];
    }

    /// <summary>True when a window's app identity or executable name matches <paramref name="browser"/>.</summary>
    public static bool MatchesBrowserProcess(string browser, string? appIdOrExe)
    {
        if (string.IsNullOrWhiteSpace(browser) || string.IsNullOrWhiteSpace(appIdOrExe))
        {
            return false;
        }
        var candidate = appIdOrExe.Trim();
        var slash = candidate.LastIndexOfAny(['\\', '/']);
        if (slash >= 0 && slash + 1 < candidate.Length)
        {
            candidate = candidate[(slash + 1)..];
        }
        foreach (var expected in CandidateProcesses(browser))
        {
            if (string.Equals(candidate, expected, StringComparison.OrdinalIgnoreCase)
                || candidate.Contains(expected, StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }
}
