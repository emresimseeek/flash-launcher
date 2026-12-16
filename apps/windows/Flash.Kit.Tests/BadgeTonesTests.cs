using Flash.Kit.Actions;
using Flash.Kit.Icons;

namespace Flash.Kit.Tests;

/// <summary>The tone a settings page, a command and a launcher row's coloured badge gets.</summary>
public sealed class BadgeTonesTests
{
    [Theory]
    [InlineData("general", BadgeTone.Slate)]
    [InlineData("appearance", BadgeTone.Rose)]
    [InlineData("desktop_shell", BadgeTone.Sky)]
    [InlineData("commands", BadgeTone.Violet)]
    [InlineData("ai", BadgeTone.Magenta)]
    [InlineData("clipboard", BadgeTone.Indigo)]
    [InlineData("snippets", BadgeTone.Emerald)]
    [InlineData("quicklinks", BadgeTone.Sky)]
    [InlineData("files", BadgeTone.Azure)]
    [InlineData("dictation", BadgeTone.Teal)]
    [InlineData("plugins", BadgeTone.Magenta)]
    [InlineData("no_such_page", BadgeTone.Slate)]
    public void EachSettingsPageHasItsFamilyTone(string page, BadgeTone tone) =>
        Assert.Equal(tone, BadgeTones.ForSettingsPage(page));

    [Theory]
    [InlineData("clipboard.history", BadgeTone.Indigo)]
    [InlineData("calendar.schedule", BadgeTone.Coral)]
    [InlineData("system.lock", BadgeTone.Slate)]
    [InlineData("system.monitor", BadgeTone.Emerald)]
    [InlineData("tool.snap_zones", BadgeTone.Violet)]
    [InlineData("tool.world_clock", BadgeTone.Teal)]
    [InlineData("ai.chat", BadgeTone.Magenta)]
    [InlineData("files.search", BadgeTone.Azure)]
    [InlineData("calculator.history", BadgeTone.Amber)]
    [InlineData("a.key.added.later", BadgeTone.Violet)]
    [InlineData("", BadgeTone.Violet)]
    public void ACommandRowTakesItsIconKeyTone(string iconKey, BadgeTone tone) =>
        Assert.Equal(tone, BadgeTones.ForRow(RecordKinds.Command, iconKey));

    [Fact]
    public void OtherRowsTakeTheirKindTone()
    {
        Assert.Equal(BadgeTone.Amber, BadgeTones.ForRow(RecordKinds.Calculator, ""));
        Assert.Equal(BadgeTone.Sky, BadgeTones.ForRow(RecordKinds.Quicklink, "anything"));
        Assert.Equal(BadgeTone.Emerald, BadgeTones.ForRow(RecordKinds.Snippet, ""));
        Assert.Equal(BadgeTone.Indigo, BadgeTones.ForRow(RecordKinds.Clip, ""));
        Assert.Equal(BadgeTone.Azure, BadgeTones.ForRow(RecordKinds.Folder, ""));
    }

    [Fact]
    public void ACommandKeepsItsLauncherToneOnTheCommandsPage()
    {
        Assert.Equal(BadgeTones.ForRow(RecordKinds.Command, "clipboard.history"),
            BadgeTones.ForCommandItem("commands:clipboard.history", BadgeTone.Slate));
        Assert.Equal(BadgeTones.ForRow(RecordKinds.Snippet, ""), BadgeTones.ForCommandItem("snippets:sig", BadgeTone.Slate));
        Assert.Equal(BadgeTone.Slate, BadgeTones.ForCommandItem("apps:notepad", BadgeTone.Slate));
        Assert.Equal(BadgeTone.Magenta, BadgeTones.ForCommandItem("noColonKey", BadgeTone.Magenta));
    }
}
