using Flash.Core;
using Flash.Kit.Files;
using Flash.Kit.HotKey;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless guards for the single Space Black and casual-copy pass: user-facing status and error lines
/// avoid internal developer jargon such as config.toml, indexed, WASM, Sandbox, or runtime.
/// </summary>
public sealed class ObsidianAndCasualCopyTests
{
    private static readonly string[] _bannedTerms =
    [
        "config.toml",
        "indexed",
        "indexing",
        "wasm",
        "sandbox",
        "runtime",
    ];

    [Fact]
    public void UserFacingStatusAndErrorLinesAvoidDeveloperJargon()
    {
        var status = new FilesStatus();
        var lines = new List<string>
        {
            status.IndexLine,
            status.HelperLine,
            FilesStatus.Following,
            FilesStatus.DriveAway,
            SettingErrors.IoText,
            SettingErrors.NoCoreText,
            SettingErrors.PinCapText,
            SettingErrors.Text(new FlashException(FlashErrorKind.ConfigInvalid, "parse error at line 4", "")),
            SettingErrors.Text(new FlashException(FlashErrorKind.ConfigInvalid, "parse error", "")),
            AdvancedPageModel.ConfigOpenFailedText,
            FilesPageModel.SkipNote,
            FilesPageModel.HiddenLabel,
        };

        status.OnProgress(new IndexStatus(IndexState.Loading, 0, 0, 0, 0, false, false, false));
        lines.Add(status.IndexLine);
        status.OnProgress(new IndexStatus(IndexState.Scanning, 0, 42, 0, 0, false, false, false));
        lines.Add(status.IndexLine);
        status.OnProgress(new IndexStatus(IndexState.Ready, 1200, 0, 0, 0, true, false, false));
        lines.Add(status.IndexLine);
        status.OnProgress(new IndexStatus(IndexState.Ready, 16_000_000, 0, 0, 0, false, false, true));
        lines.Add(status.IndexLine);
        status.OnProgress(new IndexStatus(IndexState.Empty, 0, 0, 0, 0, false, false, false));
        lines.Add(status.IndexLine);
        status.OnProgress(new IndexStatus(IndexState.Ready, 500, 0, 0, 0, false, false, false));
        lines.Add(status.IndexLine);
        status.OnError(new FlashException(FlashErrorKind.Io, "i/o error while opening the file index", "(os error 3)"));
        lines.Add(status.IndexLine);
        status.OnError(new FlashException(FlashErrorKind.Io, "i/o error while scanning folders", "(os error 5)"));
        lines.Add(status.IndexLine);

        var center = new HotKeyCenter(new FakeRegistrar(), new FakeLayout());
        _ = center.Apply("42");
        if (center.StatusText is { } hotkeyLine)
        {
            lines.Add(hotkeyLine);
        }

        foreach (var line in lines)
        {
            foreach (var term in _bannedTerms)
            {
                Assert.DoesNotContain(term, line, StringComparison.OrdinalIgnoreCase);
            }
        }
    }

    private sealed class FakeRegistrar : IHotkeyRegistrar
    {
        public int Register(HotKeyModifiers modifiers, uint virtualKey) => 0;
        public void Unregister() { }
    }

    private sealed class FakeLayout : IKeyboardLayout
    {
        public uint VirtualKeyForScanCode(uint scanCode) => 0x20;
    }
}
