namespace Flash.Kit.WebPanel;

/// <summary>A launcher key pressed inside the page, which the page's own window never hands to the launcher.</summary>
public enum WebPageKey
{
    /// <summary>Esc: closes the actions menu, the address field, then the page.</summary>
    Escape,
    /// <summary>Ctrl+Enter: Open in Browser.</summary>
    OpenInBrowser,
    /// <summary>Ctrl+K: the panel's actions.</summary>
    Actions,
    /// <summary>Ctrl+L: the address field.</summary>
    Address,
    /// <summary>Ctrl+R: reload, or stop while loading.</summary>
    Reload,
    /// <summary>Ctrl+[ or Alt+Left: back.</summary>
    Back,
    /// <summary>Ctrl+] or Alt+Right: forward.</summary>
    Forward,
    /// <summary>Ctrl+plus: zoom in.</summary>
    ZoomIn,
    /// <summary>Ctrl+minus: zoom out.</summary>
    ZoomOut,
    /// <summary>Ctrl+0: the default zoom.</summary>
    ZoomReset,
    /// <summary>Ctrl+Shift+C: Copy URL.</summary>
    CopyUrl,
    /// <summary>Ctrl+,: Settings.</summary>
    Settings,
}

/// <summary>
/// The page's keys as web messages. The web view takes the keyboard in its own window, so a script the panel adds
/// to every top-level document posts the panel's keys. Any page can post anything, so a message counts only with
/// the host's secret, which lives in the script's closure where page code cannot read it, and the script answers
/// only real key presses.
/// </summary>
public static class WebPanelKeys
{
    /// <summary>What every key message starts with.</summary>
    public const string Prefix = "flash-key:";

    // Each key's word: the script posts a plain string, which arrives as JSON, quoted; neither the words nor the
    // secret's hex digits need escaping.
    private static readonly (string Word, WebPageKey Key)[] _words =
    [
        ("escape", WebPageKey.Escape),
        ("open-in-browser", WebPageKey.OpenInBrowser),
        ("actions", WebPageKey.Actions),
        ("address", WebPageKey.Address),
        ("reload", WebPageKey.Reload),
        ("back", WebPageKey.Back),
        ("forward", WebPageKey.Forward),
        ("zoom-in", WebPageKey.ZoomIn),
        ("zoom-out", WebPageKey.ZoomOut),
        ("zoom-reset", WebPageKey.ZoomReset),
        ("copy-url", WebPageKey.CopyUrl),
        ("settings", WebPageKey.Settings),
    ];

    /// <summary>The word the script posts for each key.</summary>
    public static IEnumerable<string> Words => _words.Select(w => w.Word);

    /// <summary>
    /// The script added before each document. In the top-level document only, outside a composition, the panel's
    /// keys from the search field (Esc, Ctrl+Enter, Ctrl+K, Ctrl+L, Ctrl+R, Ctrl+[ and Ctrl+], the zoom keys,
    /// Ctrl+,) and its actions' own shortcuts (Alt+Left, Alt+Right, Ctrl+Shift+C) are kept from the page and
    /// posted to the panel; every other key stays the page's. Letters follow the layout, as Windows' key codes
    /// do, falling back to the key's place on layouts without Latin letters; AltGr (Ctrl with Alt) types. Each
    /// message carries <paramref name="secret"/>, and a synthetic key event from the page posts nothing.
    /// </summary>
    public static string ScriptFor(string secret)
    {
        ArgumentException.ThrowIfNullOrEmpty(secret);
        return "(() => {"
        + "if (window !== window.top || !window.chrome || !window.chrome.webview) { return; }"
        + "const post = window.chrome.webview.postMessage.bind(window.chrome.webview);"
        + "const letter = (e) => /^[a-z]$/i.test(e.key) ? e.key.toLowerCase()"
        + " : e.code.startsWith('Key') ? e.code.slice(3).toLowerCase() : '';"
        + "const withCtrl = (e) => {"
        + "const l = letter(e);"
        + "if (e.shiftKey) { return l === 'c' ? 'copy-url' : e.code === 'Equal' ? 'zoom-in' : null; }"
        + "if (l === 'k') { return 'actions'; }"
        + "if (l === 'l') { return 'address'; }"
        + "if (l === 'r') { return 'reload'; }"
        + "switch (e.code) {"
        + "case 'Enter': case 'NumpadEnter': return 'open-in-browser';"
        + "case 'BracketLeft': return 'back';"
        + "case 'BracketRight': return 'forward';"
        + "case 'Equal': case 'NumpadAdd': return 'zoom-in';"
        + "case 'Minus': case 'NumpadSubtract': return 'zoom-out';"
        + "case 'Digit0': case 'Numpad0': return 'zoom-reset';"
        + "case 'Comma': return 'settings';"
        + "default: return null;"
        + "}"
        + "};"
        + "const nameOf = (e) => {"
        + "if (e.isComposing || e.metaKey) { return null; }"
        + "if (e.altKey) {"
        + "if (e.ctrlKey || e.shiftKey) { return null; }"
        + "return e.key === 'ArrowLeft' ? 'back' : e.key === 'ArrowRight' ? 'forward' : null;"
        + "}"
        + "if (!e.ctrlKey) { return e.key === 'Escape' && !e.shiftKey ? 'escape' : null; }"
        + "return withCtrl(e);"
        + "};"
        + "window.addEventListener('keydown', (e) => {"
        + "if (!e.isTrusted) { return; }"
        + "const name = nameOf(e);"
        + "if (name === null) { return; }"
        + "e.preventDefault(); e.stopImmediatePropagation();"
        + "post('" + Prefix + secret + ":' + name);"
        + "}, true);"
        + "})();";
    }

    /// <summary>A fresh secret for one web view's key messages: 32 random hex digits.</summary>
    public static string NewSecret() => Convert.ToHexString(System.Security.Cryptography.RandomNumberGenerator.GetBytes(16));

    /// <summary>The message the script posts for <paramref name="word"/> with <paramref name="secret"/>, as the web
    /// view hands it over in JSON.</summary>
    public static string MessageJson(string secret, string word) => "\"" + Prefix + secret + ":" + word + "\"";

    /// <summary>
    /// The key a message names, from the message as the web view hands it over in JSON, or null for anything else
    /// a page might post, including a key word without <paramref name="secret"/>. Only the exact quoted forms
    /// match, so no JSON is parsed.
    /// </summary>
    public static WebPageKey? Parse(string? messageJson, string secret)
    {
        ArgumentException.ThrowIfNullOrEmpty(secret);
        foreach (var (word, key) in _words)
        {
            if (string.Equals(messageJson, MessageJson(secret, word), StringComparison.Ordinal))
            {
                return key;
            }
        }
        return null;
    }

    /// <summary>
    /// Whether a key in the search field may still reach the launcher's own handlers while the web panel draws.
    /// Only Ctrl+, (Settings) does, as on the Mac; Enter, the arrows, Backspace, typing and the rows' shortcuts
    /// would act on the rows hidden under the page.
    /// </summary>
    public static bool ReachesLauncher(int virtualKey, bool isControlDown) => isControlDown && virtualKey == CommaKey;

    private const int CommaKey = 0xBC;
}
