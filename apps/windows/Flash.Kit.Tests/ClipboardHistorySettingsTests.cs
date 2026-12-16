using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Clipboard;
using Flash.Kit.Launcher;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>v0.1.5 clipboard parity: retention, encryption at rest and per-app auto-tags on the Clipboard page,
/// the clipboard scope's tag filter, Copy Formatted JSON, and an inline script's live line on its row.</summary>
public sealed class ClipboardHistorySettingsTests
{
    private static (SettingsCore Core, ClipboardPageModel Model) Page(params (string Key, string Value)[] values)
    {
        var core = new SettingsCore();
        foreach (var (key, value) in values)
        {
            core.Values[key] = value;
        }
        var model = new ClipboardPageModel(core, new SettingsServices());
        model.Reload();
        return (core, model);
    }

    [Fact]
    public void MissingHistorySettingsReadAsTheCoreDefaults()
    {
        var (_, model) = Page();
        using (model)
        {
            Assert.Equal(90, model.RetentionDays);
            Assert.False(model.EncryptAtRest);
            Assert.Empty(model.AppTagRules);
        }
    }

    [Fact]
    public void RetentionChoicesMatchTheCoreList()
    {
        Assert.Equal([1, 7, 30, 90, 180, 365, 0], ClipboardPageModel.RetentionChoices.Select(c => c.Days));
        Assert.Equal(["1 Day", "7 Days", "30 Days", "90 Days", "6 Months", "1 Year", "Unlimited"],
            ClipboardPageModel.RetentionChoices.Select(c => c.Label));
        Assert.Equal("Unlimited", ClipboardPageModel.RetentionLabel(0));
        Assert.Equal("14 Days", ClipboardPageModel.RetentionLabel(14));
    }

    [Fact]
    public void RetentionWritesAnIntegerAndRefusesAnUnlistedValueLocally()
    {
        var (core, model) = Page(("clipboard_history.retention_days", "90"));
        using (model)
        {
            model.SetRetentionDays(0);
            Assert.Equal("0", core.Values["clipboard_history.retention_days"]);
            Assert.Equal(0, model.RetentionDays);

            var writes = core.Writes.Count;
            model.SetRetentionDays(14);
            Assert.Equal(writes, core.Writes.Count);
            Assert.Equal(ClipboardPageModel.UnknownRetentionText, model.ErrorOf("retention"));
            Assert.Equal(0, model.RetentionDays);

            model.SetRetentionDays(365);
            Assert.Null(model.ErrorOf("retention"));
            Assert.Equal(365, model.RetentionDays);
        }
    }

    [Fact]
    public void AHandEditedRetentionIsReadAsWritten()
    {
        var (_, model) = Page(("clipboard_history.retention_days", "14"));
        using (model)
        {
            Assert.Equal(14, model.RetentionDays);
        }
    }

    [Fact]
    public void EncryptionWritesABoolAndARefusalKeepsTheSwitchWithTheCoreLine()
    {
        var (core, model) = Page(("clipboard_history.encrypt_at_rest", "false"));
        using (model)
        {
            model.SetEncryptAtRest(true);
            Assert.Equal("true", core.Values["clipboard_history.encrypt_at_rest"]);
            Assert.True(model.EncryptAtRest);

            core.Fail = new FlashException(FlashErrorKind.Io, "the clipboard key could not be read", "");
            model.SetEncryptAtRest(false);
            Assert.True(model.EncryptAtRest);
            Assert.NotNull(model.ErrorOf("encrypt"));

            // The same value again writes nothing.
            var writes = core.Writes.Count;
            model.SetEncryptAtRest(true);
            Assert.Equal(writes, core.Writes.Count);
        }
    }

    [Theory]
    [InlineData("code,  dev,,Code", "code, dev")]
    [InlineData(" json ", "json")]
    [InlineData(" , ,", "")]
    [InlineData("a,b,A,c", "a, b, c")]
    public void TagsAreTrimmedAndDeduplicatedAsTheCoreMatchesThem(string raw, string expected) =>
        Assert.Equal(expected, ClipboardPageModel.NormalizedTags(raw));

    [Fact]
    public void AppTagRulesAddReplaceAndRemoveThroughTheTomlMap()
    {
        var (core, model) = Page(("clipboard_history.app_tags", "{}"));
        using (model)
        {
            Assert.True(model.SetAppTagRule(" Code.exe ", "code,  dev"));
            Assert.Equal("{ \"Code.exe\" = \"code, dev\" }", core.Values["clipboard_history.app_tags"]);
            Assert.True(model.SetAppTagRule("com.example.Editor", "notes"));
            Assert.Equal([new AppRule("Code.exe", "code, dev"), new AppRule("com.example.Editor", "notes")], model.AppTagRules);

            // Other casing replaces the rule instead of shadowing it.
            Assert.True(model.SetAppTagRule("code.exe", "work"));
            Assert.Equal([new AppRule("code.exe", "work"), new AppRule("com.example.Editor", "notes")], model.AppTagRules);

            model.RemoveAppTagRule("com.example.Editor");
            Assert.Equal([new AppRule("code.exe", "work")], model.AppTagRules);
            model.RemoveAppTagRule("code.exe");
            Assert.Equal("{}", core.Values["clipboard_history.app_tags"]);
            Assert.Null(model.ErrorOf("appTags"));
        }
    }

    [Fact]
    public void AppTagRulesRefuseABlankIdOrNoTagsWithoutWriting()
    {
        var (core, model) = Page(("clipboard_history.app_tags", "{}"));
        using (model)
        {
            Assert.False(model.SetAppTagRule("  ", "code"));
            Assert.Equal(ClipboardPageModel.MissingAppIdText, model.ErrorOf("appTags"));
            Assert.False(model.SetAppTagRule("code.exe", " , "));
            Assert.Equal(ClipboardPageModel.MissingTagsText, model.ErrorOf("appTags"));
            Assert.Empty(core.Writes);

            core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "at most 256 per-app tag rules", "");
            Assert.False(model.SetAppTagRule("code.exe", "code"));
            Assert.Equal("{}", core.Values["clipboard_history.app_tags"]);
            Assert.NotNull(model.ErrorOf("appTags"));
        }
    }

    [Fact]
    public void TheClipboardPageReloadsOnBothClipboardSections()
    {
        Assert.Equal(["clipboard", "clipboard_history"], ClipboardPageModel.Sections);
        var registry = new SettingsPageRegistry();
        registry.Register(new("clipboard", "Clipboard", "Paste", c => new ClipboardPageModel(c, new SettingsServices()),
            ClipboardPageModel.Sections, (_, _) => new object()));
        var core = new SettingsCore();
        var settings = new SettingsModel(registry, core, new MemoryStore());
        var model = (ClipboardPageModel)settings.Select("clipboard");
        model.Reload();
        Assert.Equal(90, model.RetentionDays);

        core.Values["clipboard_history.retention_days"] = "7";
        settings.OnSettingsChanged("clipboard_history");
        Assert.Equal(7, model.RetentionDays);
        core.Values["clipboard.ignored_apps"] = "[\"a.exe\"]";
        settings.OnSettingsChanged("clipboard");
        Assert.Equal(["a.exe"], model.Ignored);
        settings.Close();
    }

    [Fact]
    public void ClipTagsComeFromTheRulesPlusJson()
    {
        Assert.Equal(["json"], ClipTagFilter.Tags(null));
        var rules = new Dictionary<string, string> { ["code.exe"] = "code, Dev", ["term.exe"] = "dev,shell , JSON" };
        // The first spelling met wins, as on the Mac; the built-in json comes last.
        Assert.Equal(["code", "Dev", "JSON", "shell"], ClipTagFilter.Tags(rules));
    }

    [Fact]
    public void ThePickerKeepsTheKindsAtTheirIndexesAndAddsTheTags()
    {
        IReadOnlyList<string> tags = ["code", "json"];
        Assert.Equal(["All Types", "Text", "Images", "Files", "#code", "#json"], ClipTagFilter.PickerEntries(tags));
        Assert.Equal(1, ClipTagFilter.PickerIndex(ClipKindFilter.Text, "", tags));
        Assert.Equal(5, ClipTagFilter.PickerIndex(ClipKindFilter.All, "json", tags));
        // A tag no longer offered falls back to the kind entry.
        Assert.Equal(0, ClipTagFilter.PickerIndex(ClipKindFilter.All, "gone", tags));
        Assert.Equal("code", ClipTagFilter.TagAt(4, tags));
        Assert.Null(ClipTagFilter.TagAt(2, tags));
        Assert.Null(ClipTagFilter.TagAt(6, tags));
    }

    private static (FakeCore Core, SearchSession Session, List<PickedAction> Performed) ClipSession()
    {
        var core = new FakeCore();
        core.SettingValues[ClipTagFilter.SettingKey] = "{ \"code.exe\" = \"code, dev\" }";
        var performed = new List<PickedAction>();
        var session = new SearchSession(core, new FakeTimers(), performed.Add) { CheckNow = () => { } };
        return (core, session, performed);
    }

    [Fact]
    public void APickedTagNarrowsTheClipboardSearchAndAKindDropsIt()
    {
        var (core, session, _) = ClipSession();
        session.EnterClipboardScope();
        Assert.Equal(["code", "dev", "json"], session.ClipTags);
        Assert.Equal((ClipKinds.All, ""), core.Filters.Last());

        session.SetClipFilter(ClipKindFilter.Images);
        session.SetClipTag("json");
        Assert.Equal(ClipKindFilter.All, session.ClipFilter);
        Assert.Equal((ClipKinds.All, "json"), core.Filters.Last());
        session.TextChanged("abc");
        Assert.Equal((ClipKinds.All, "json"), core.Filters.Last());
        Assert.Equal(SearchScope.Clipboard, core.Scopes.Last());

        Assert.True(session.StepFilter(backwards: false));
        Assert.Equal("", session.ClipTag);
        Assert.Equal((ClipKinds.Text, ""), core.Filters.Last());

        session.SetClipTag("code");
        session.SetClipFilter(ClipKindFilter.All);
        Assert.Equal("", session.ClipTag);
        Assert.Equal((ClipKinds.All, ""), core.Filters.Last());
    }

    [Fact]
    public void TypedHashTextIsAQueryNeverATag()
    {
        var (core, session, _) = ClipSession();
        session.EnterClipboardScope();
        session.TextChanged("#ff00aa");
        Assert.Equal("#ff00aa", core.Searches.Last());
        Assert.Equal((ClipKinds.All, ""), core.Filters.Last());
        session.TextChanged("#json");
        Assert.Equal("#json", core.Searches.Last());
        Assert.Equal("", session.ClipTag);
    }

    [Fact]
    public void LeavingTheScopeDropsTheTagAndOtherScopesNeverTakeIt()
    {
        var (core, session, _) = ClipSession();
        session.EnterClipboardScope();
        session.SetClipTag("dev");
        Assert.True(session.Escape());
        Assert.False(session.InClipboardScope);
        Assert.Equal("", session.ClipTag);
        Assert.Empty(session.ClipTags);
        session.SetClipTag("dev");
        Assert.Equal("", session.ClipTag);

        session.EnterScope(SearchScope.Snippets);
        Assert.Equal((ClipKinds.All, ""), core.Filters.Last());
        session.EnterClipboardScope();
        Assert.Equal("", session.ClipTag);
    }

    [Fact]
    public void CopyFormattedJsonActivatesWithTheFifthPickAndCopiesTheCoreText()
    {
        var (core, session, performed) = ClipSession();
        session.EnterClipboardScope();
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, ("{\"a\":1}", RecordKinds.Clip)));
        core.Activations.Enqueue((_, _, _) => new FlashAction(FlashActionKind.CopyText, "{\n  \"a\": 1\n}"));
        session.Activate(Pick.Action5);
        Assert.Equal(Pick.Action5, core.Picks.Last());
        var picked = Assert.Single(performed);
        Assert.Equal(FlashActionKind.CopyText, picked.Action.Kind);
        Assert.Equal("{\n  \"a\": 1\n}", picked.Action.Argument);
        Assert.True(Enum.IsDefined(Pick.Action5));
    }

    private static ResultRecord Row(ushort kind, string accessory) => new(0, 1, kind, 1, "Weather", "", "", accessory, []);

    [Fact]
    public void AnInlineScriptsLiveLineTakesTheKindsPlace()
    {
        Assert.Equal("Script Command", RowAccessory.Label(Row(RecordKinds.Script, "")));
        Assert.False(RowAccessory.IsAccessory(Row(RecordKinds.Script, "  ")));
        Assert.Equal("18°C sunny", RowAccessory.Label(Row(RecordKinds.Script, " 18°C sunny \r\nwind 3 m/s")));
        Assert.True(RowAccessory.IsAccessory(Row(RecordKinds.Script, "18°C")));
        Assert.Equal(double.PositiveInfinity, RowAccessory.MaxWidth(0));
        Assert.True(RowAccessory.MaxWidth(500) < 500);
    }

    [Fact]
    public void HistorySettingsRoundTripThroughTheRealCore()
    {
        using var scratch = new Scratch("clipboard-history-core");
        // The in-memory vault keeps the clipboard key out of the machine's Credential Manager.
        var start = Flash.Kit.App.CoreStart.Open(scratch.Path, _ => { }, null, Flash.Kit.Secrets.SecretVault.InMemory());
        using var real = start.Core!;
        var client = new CoreClient(real);
        using var model = new ClipboardPageModel(client, new SettingsServices());
        model.Reload();
        Assert.Equal(ClipboardPageModel.DefaultRetentionDays, model.RetentionDays);
        Assert.False(model.EncryptAtRest);
        Assert.Empty(model.AppTagRules);

        foreach (var choice in ClipboardPageModel.RetentionChoices.Reverse())
        {
            model.SetRetentionDays(choice.Days);
            Assert.Null(model.ErrorOf("retention"));
            Assert.Equal(choice.Days, model.RetentionDays);
        }

        Assert.True(model.SetAppTagRule("com.example.Editor", "code, dev"));
        Assert.True(model.SetAppTagRule("code.exe", "json, work"));
        model.Reload();
        Assert.Equal([new AppRule("code.exe", "json, work"), new AppRule("com.example.Editor", "code, dev")], model.AppTagRules);
        model.RemoveAppTagRule("code.exe");
        Assert.Equal([new AppRule("com.example.Editor", "code, dev")], model.AppTagRules);
        Assert.Null(model.ErrorOf("appTags"));

        model.SetEncryptAtRest(true);
        Assert.Null(model.ErrorOf("encrypt"));
        Assert.True(model.EncryptAtRest);
        model.SetEncryptAtRest(false);
        Assert.Null(model.ErrorOf("encrypt"));
        Assert.False(model.EncryptAtRest);

        _ = client.Search("", SearchScope.Clipboard, ClipKinds.All, "code");
        var session = new SearchSession(client, new FakeTimers(), _ => { }) { CheckNow = () => { } };
        session.EnterClipboardScope();
        Assert.Equal(["code", "dev", "json"], session.ClipTags);
    }

    [Fact]
    public void WindowsClipboardSettingsFiltersOutMacOsBundleIds()
    {
        var (core, model) = Page(("clipboard.ignored_apps", "[\"com.apple.Passwords\", \"com.apple.keychainaccess\", \"1password.exe\", \"Microsoft.WindowsTerminal_8wekyb3d8bbwe!App\"]"));
        using (model)
        {
            Assert.True(ClipboardPageModel.IsMacOsOnlyAppId("com.apple.Passwords"));
            Assert.True(ClipboardPageModel.IsMacOsOnlyAppId("COM.APPLE.keychainaccess"));
            Assert.False(ClipboardPageModel.IsMacOsOnlyAppId("1password.exe"));
            Assert.Equal(["1password.exe", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"], model.Ignored);

            model.AddIgnored("Bitwarden.exe");
            Assert.Equal(["1password.exe", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "bitwarden.exe"], model.Ignored);
            Assert.DoesNotContain("com.apple.", core.Values["clipboard.ignored_apps"], StringComparison.OrdinalIgnoreCase);
        }
    }

    [Fact]
    public void DefaultMacOsOnlyIgnoredAppsReadsEmptyOnWindows()
    {
        var (_, model) = Page(("clipboard.ignored_apps", "[\"com.apple.Passwords\", \"com.apple.keychainaccess\"]"));
        using (model)
        {
            Assert.Empty(model.Ignored);
        }
    }
}
