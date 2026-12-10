using Flash.Kit.HotKey;

namespace Flash.Kit.Tests;

public sealed class HotKeyTests
{
    // Written out by hand, not read from the core, so a code the core adds fails here until it is mapped.
    private static readonly string[] _coreCodes =
    [
        "Space", "Enter", "Tab", "Escape", "Backspace", "Delete", "Insert", "Home", "End", "PageUp", "PageDown",
        "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Minus", "Equal", "BracketLeft", "BracketRight",
        "Backslash", "Semicolon", "Quote", "Backquote", "Comma", "Period", "Slash", "IntlBackslash",
        "NumpadAdd", "NumpadSubtract", "NumpadMultiply", "NumpadDivide", "NumpadDecimal", "NumpadEnter",
        .. Enumerable.Range('A', 26).Select(c => $"Key{(char)c}"),
        .. Enumerable.Range(0, 10).Select(d => $"Digit{d}"),
        .. Enumerable.Range(0, 10).Select(d => $"Numpad{d}"),
        .. Enumerable.Range(1, 24).Select(n => $"F{n}"),
    ];

    [Fact]
    public void ComboParsesDefaultLauncherHotkey()
    {
        var (combo, error) = Combo.FromSettingFragment("\"alt+Space\"");
        Assert.Null(error);
        Assert.Equal(HotKeyModifiers.Alt | HotKeyModifiers.NoRepeat, combo!.RegisterFlags);
        Assert.Equal(new KeyTarget.Virtual(KeyCodes.Vk.Space), KeyCodes.For(combo.Code));
    }

    [Fact]
    public void ComboMapsCmdToTheWindowsKey()
    {
        var combo = Combo.Parse("cmd+Space")!;
        Assert.Equal(HotKeyModifiers.Win, combo.Modifiers);
        Assert.Equal("Win+Space", combo.Display);
    }

    [Fact]
    public void ComboCoversEveryCoreCode()
    {
        var unsupported = _coreCodes.Where(c => KeyCodes.For(c) is KeyTarget.Unsupported).ToArray();
        // NumpadEnter shares VK_RETURN with Enter, so registering it would take Enter too.
        Assert.Equal(["NumpadEnter"], unsupported);
        Assert.Equal(103, _coreCodes.Length);
    }

    [Fact]
    public void KeyCodesMatchTheSdkValues()
    {
        // Values from the Virtual-Key Codes page and the scan-code table of the keyboard input overview.
        Assert.Equal(0x20u, KeyCodes.Vk.Space);
        Assert.Equal(0x0Du, KeyCodes.Vk.Return);
        Assert.Equal(0x09u, KeyCodes.Vk.Tab);
        Assert.Equal(0x1Bu, KeyCodes.Vk.Escape);
        Assert.Equal(0x08u, KeyCodes.Vk.Back);
        Assert.Equal(0x2Eu, KeyCodes.Vk.Delete);
        Assert.Equal(0x2Du, KeyCodes.Vk.Insert);
        Assert.Equal(0x24u, KeyCodes.Vk.Home);
        Assert.Equal(0x23u, KeyCodes.Vk.End);
        Assert.Equal(0x21u, KeyCodes.Vk.Prior);
        Assert.Equal(0x22u, KeyCodes.Vk.Next);
        Assert.Equal(0x25u, KeyCodes.Vk.Left);
        Assert.Equal(0x26u, KeyCodes.Vk.Up);
        Assert.Equal(0x27u, KeyCodes.Vk.Right);
        Assert.Equal(0x28u, KeyCodes.Vk.Down);
        Assert.Equal(new KeyTarget.Virtual(0x70), KeyCodes.For("F1"));
        Assert.Equal(new KeyTarget.Virtual(0x7B), KeyCodes.For("F12"));
        Assert.Equal(new KeyTarget.Virtual(0x87), KeyCodes.For("F24"));
        Assert.Equal(new KeyTarget.Virtual(0x60), KeyCodes.For("Numpad0"));
        Assert.Equal(new KeyTarget.Virtual(0x69), KeyCodes.For("Numpad9"));
        Assert.Equal(new KeyTarget.Virtual(0x6B), KeyCodes.For("NumpadAdd"));
        Assert.Equal(new KeyTarget.Virtual(0x6D), KeyCodes.For("NumpadSubtract"));
        Assert.Equal(new KeyTarget.Virtual(0x6A), KeyCodes.For("NumpadMultiply"));
        Assert.Equal(new KeyTarget.Virtual(0x6F), KeyCodes.For("NumpadDivide"));
        Assert.Equal(new KeyTarget.Virtual(0x6E), KeyCodes.For("NumpadDecimal"));
        Assert.Equal(new KeyTarget.Scan(0x1E), KeyCodes.For("KeyA"));
        Assert.Equal(new KeyTarget.Scan(0x2C), KeyCodes.For("KeyZ"));
        Assert.Equal(new KeyTarget.Scan(0x02), KeyCodes.For("Digit1"));
        Assert.Equal(new KeyTarget.Scan(0x0B), KeyCodes.For("Digit0"));
        Assert.Equal(new KeyTarget.Scan(0x29), KeyCodes.For("Backquote"));
        Assert.Equal(new KeyTarget.Scan(0x56), KeyCodes.For("IntlBackslash"));
        Assert.Equal(new KeyTarget.Scan(0x35), KeyCodes.For("Slash"));
    }

    [Theory]
    [InlineData("")]
    [InlineData("alt+")]
    [InlineData("alt+ctrl+Space")]
    [InlineData("alt+alt+Space")]
    [InlineData("meta+Space")]
    [InlineData("alt + Space")]
    public void ComboRejectsMalformedText(string text) => Assert.Null(Combo.Parse(text));

    [Fact]
    public void SettingFragmentIsUnquoted()
    {
        Assert.Equal(Combo.Parse("ctrl+alt+KeyA"), Combo.FromSettingFragment("  \"ctrl+alt+KeyA\" ").Combo);
        Assert.Equal(ComboError.NotAString, Combo.FromSettingFragment("alt+Space").Error);
        Assert.Equal(ComboError.NotAString, Combo.FromSettingFragment("'alt+Space'").Error);
        Assert.Equal(ComboError.NotAString, Combo.FromSettingFragment("\"alt+\"Space\"").Error);
        Assert.Equal("\\Space", Combo.FromSettingFragment("\"alt+\\\\Space\"").Combo!.Code);
        Assert.Equal(ComboError.Malformed, Combo.FromSettingFragment("\"alt+\"").Error);
        Assert.Equal(ComboError.NotAString, Combo.FromSettingFragment("\"alt+\\nSpace\"").Error);
    }

    [Fact]
    public void ComboDisplayUsesWindowsNames()
    {
        Assert.Equal("Alt+Space", Combo.Parse("alt+Space")!.Display);
        Assert.Equal("Ctrl+Alt+Shift+F11", Combo.Parse("ctrl+alt+shift+F11")!.Display);
        Assert.Equal("Ctrl+Win+K", Combo.Parse("ctrl+cmd+KeyK")!.Display);
        Assert.Equal("Alt+Esc", Combo.Parse("alt+Escape")!.Display);
    }

    [Fact]
    public void TakenShowsTheConflictMessage()
    {
        var registrar = new FakeRegistrar();
        registrar.Errors.Enqueue(HotKeyCenter.ErrorHotkeyAlreadyRegistered);
        var center = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Taken, center.Apply("\"alt+Space\""));
        Assert.Equal("Alt+Space is used by another app. Choose another shortcut.", center.StatusText);
        Assert.Null(center.Registered);
        Assert.Equal(["register 4001 20"], registrar.Calls);
    }

    [Fact]
    public void InvalidEditDuringThePauseKeepsTheHeldCombo()
    {
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Registered, center.Apply("\"alt+Space\""));
        center.Pause();
        Assert.Equal(HotKeyOutcome.Invalid, center.Apply("\"not a combo\""));
        Assert.Equal(HotKeyOutcome.Invalid, center.Resume());
        Assert.Equal("Alt+Space", center.Registered?.Display);
        Assert.Equal(["register 4001 20", "unregister", "register 4001 20"], registrar.Calls);
    }

    [Fact]
    public void OtherErrorShowsItsNumber()
    {
        var registrar = new FakeRegistrar();
        registrar.Errors.Enqueue(5);
        var center = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Failed, center.Apply("\"alt+Space\""));
        Assert.Equal("Alt+Space could not be registered (error 5)", center.StatusText);
        Assert.Equal(HotKeyOutcome.Unsupported, center.Apply("\"alt+NumpadEnter\""));
        Assert.Equal("Alt+NumpadEnter is not supported on Windows", center.StatusText);
        Assert.Equal(HotKeyOutcome.Invalid, center.Apply("42"));
        Assert.Equal("Your saved launcher shortcut is not valid", center.StatusText);
    }

    [Fact]
    public void UnregisterComesBeforeRegister()
    {
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Registered, center.Apply("\"alt+Space\""));
        Assert.Equal(HotKeyOutcome.Registered, center.Apply("\"alt+Space\""));
        Assert.Equal(HotKeyOutcome.Registered, center.Apply("\"ctrl+alt+KeyA\""));
        Assert.Equal(["register 4001 20", "unregister", "register 4003 41"], registrar.Calls);
        Assert.Null(center.StatusText);
    }

    [Fact]
    public void FailedChangeKeepsThePreviousCombo()
    {
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout());
        _ = center.Apply("\"alt+Space\"");
        registrar.Errors.Enqueue(HotKeyCenter.ErrorHotkeyAlreadyRegistered);
        Assert.Equal(HotKeyOutcome.Taken, center.Apply("\"ctrl+alt+KeyX\""));
        Assert.Equal("Alt+Space", center.Registered!.Display);
        Assert.Equal(HotKeyCenter.ErrorHotkeyAlreadyRegistered, center.Error);
        Assert.Equal("Ctrl+Alt+X is used by another app. Choose another shortcut.", center.StatusText);
        Assert.Equal(["register 4001 20", "unregister", "register 4003 58", "register 4001 20"], registrar.Calls);
    }

    [Fact]
    public void InvalidChangeKeepsThePreviousCombo()
    {
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout());
        _ = center.Apply("\"alt+Space\"");
        Assert.Equal(HotKeyOutcome.Invalid, center.Apply("42"));
        Assert.Equal("Alt+Space", center.Registered!.Display);
        Assert.Null(center.Wanted);
        Assert.Equal("Your saved launcher shortcut is not valid", center.StatusText);
        Assert.Equal(["register 4001 20"], registrar.Calls);
        Assert.Equal(HotKeyOutcome.Registered, center.Apply("\"alt+Space\""));
        Assert.Equal(["register 4001 20", "unregister", "register 4001 20"], registrar.Calls);
    }

    [Fact]
    public void InvalidSettingAtStartRegistersNothing()
    {
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Invalid, center.Apply("42"));
        Assert.Null(center.Registered);
        Assert.Empty(registrar.Calls);
    }

    [Fact]
    public void HotkeyReRegistersOnSettingChange()
    {
        using var scratch = new Scratch("hotkey");
        using var core = new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = scratch.Path, OnEvent = _ => { } });
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Registered, center.Apply(core.GetSetting("commands.launcher_hotkey")));
        Assert.Equal("Alt+Space", center.Registered!.Display);

        core.SetSetting("commands.launcher_hotkey", "\"ctrl+alt+KeyA\"");
        Assert.Equal(HotKeyOutcome.Registered, center.Apply(core.GetSetting("commands.launcher_hotkey")));
        Assert.Equal("Ctrl+Alt+A", center.Registered!.Display);
        Assert.Equal(["register 4001 20", "unregister", "register 4003 41"], registrar.Calls);
    }
}
