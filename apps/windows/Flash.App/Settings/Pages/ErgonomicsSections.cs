using System.Globalization;
using Flash.Kit.HotKey;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Paste;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// The v0.1.4 ergonomics groups, as the Mac lays them out: Esc on General, favicons and the selection prefill on
/// Quicklinks, and the Hyper key, Auto-Quit, per-app paste keys, window management and Notes on Advanced. Every
/// control writes through <see cref="ErgonomicsPageModel"/>, which shows the core's line when a write is refused.
/// </summary>
internal static class ErgonomicsSections
{
    private static readonly int[] _gapChoices = [0, 4, 8, 12, 16, 24, 32];

    /// <summary>The Hyper modifier set while the Hyper key is on, so a combo of exactly that set reads "\u2726+K" on its
    /// keycaps; null while off. Set by the app on the UI thread when <c>[hyperkey]</c> changes.</summary>
    public static HotKeyModifiers? HyperKeycapMask { get; set; }

    /// <summary>General: what Esc does.</summary>
    public static UIElement EscapeCard(ErgonomicsPageModel model) => Card(
        Row("Esc in a scope", Choices("escape", new (string, string)[] { ("back", "Goes back"), ("close", "Closes Flash") },
            EscapeRules.Value(model.EscapeBehavior), v => model.SetEscapeBehavior(EscapeRules.Parse(v)), automationId: "flash.settings.escape"),
            model.ErrorOf("escape") is { } e ? Error(e) : Note("Esc closes an open actions panel first either way.")));

    /// <summary>Quicklinks: the favicon source and the selection prefill.</summary>
    public static UIElement QuicklinksCard(ErgonomicsPageModel model) => Card(
        Row("Website icons", Choices("favicons",
            FaviconProviders.All.Select(p => (FaviconProviders.Value(p), FaviconProviders.Title(p))).ToList(),
            FaviconProviders.Value(model.FaviconProvider), v => model.SetFaviconProvider(FaviconProviders.Parse(v)), automationId: "flash.settings.favicons"),
            model.ErrorOf("favicons") is { } e ? Error(e) : Note("Off sends nothing. Otherwise only a link's public host name goes to the icon service.")),
        Row("Use selected text", Switch(model.PassSelectedText, "Use selected text", model.SetPassSelectedText, "flash.settings.passSelection"),
            Note("An empty Quicklink argument starts with the text selected in the app in front; the clipboard is not used.")));

    /// <summary>Advanced: the Hyper key.</summary>
    public static UIElement HyperCard(ErgonomicsPageModel model)
    {
        var rows = new List<UIElement>
        {
            Row("Hyper Key", Switch(model.HyperEnabled, "Hyper Key", model.SetHyperEnabled, "flash.settings.hyper"),
                Note("Hold Caps Lock to press Ctrl+Alt+Shift+Win (✦) with any key.")),
        };
        if (model.HyperEnabled)
        {
            rows.Add(Row("Quick press of Caps Lock", Choices("hyperTap", new (string, string)[] { ("escape", "Escape"), ("caps_lock", "Caps Lock"), ("none", "Nothing") },
                HyperKeySettings.TapActionValue(model.HyperTapAction), v => model.SetHyperTapAction(HyperKeySettings.ParseTapAction(v)), automationId: "flash.settings.hyperTap")));
            rows.Add(Row("Include Shift", Switch(model.HyperIncludeShift, "Include Shift", model.SetHyperIncludeShift, "flash.settings.hyperShift"),
                Note(model.HyperIncludeShift ? "✦ is Ctrl+Alt+Shift+Win." : "✦ is Ctrl+Alt+Win.")));
            rows.Add(Row("Status", Button("Restart Hook", model.RestartHyperKey, automationId: "flash.settings.hyperRestart"), Note(model.HyperStatus)));
        }
        if (model.ErrorOf("hyper") is { } error)
        {
            rows.Add(Error(error));
        }
        return Card(rows.ToArray());
    }

    /// <summary>Advanced: Auto-Quit.</summary>
    public static UIElement AutoQuitCard(ErgonomicsPageModel model)
    {
        var rows = new List<UIElement>
        {
            Row("Auto-Quit idle apps", Switch(model.AutoQuitEnabled, "Auto-Quit idle apps", model.SetAutoQuitEnabled, "flash.settings.autoQuit"),
                Note("Asks apps left in the background to close, as their own close button would. Unsaved work still asks.")),
        };
        if (model.AutoQuitEnabled)
        {
            var minutes = ErgonomicsPageModel.IdleChoices.Contains(model.AutoQuitMinutes)
                ? ErgonomicsPageModel.IdleChoices
                : ErgonomicsPageModel.IdleChoices.Append(model.AutoQuitMinutes).Order().ToList();
            rows.Add(Row("After", Choices("autoQuitMinutes", minutes.Select(m => (m.ToString(CultureInfo.InvariantCulture), $"{m} min")).ToList(),
                model.AutoQuitMinutes.ToString(CultureInfo.InvariantCulture), v => model.SetAutoQuitMinutes(int.Parse(v, CultureInfo.InvariantCulture)),
                automationId: "flash.settings.autoQuitMinutes"), Error(model.ErrorOf("autoquit"))));
            rows.Add(AppList("Never quit", model.ExcludedApps.Select(a => (a, "")).ToList(),
                model.RemoveExcludedApp, id => model.AddExcludedApp(id), model.ErrorOf("excluded"), "flash.settings.autoQuitExcluded"));
            rows.Add(TimeoutList(model));
        }
        return Card(rows.ToArray());
    }

    /// <summary>Advanced: paste keys per app.</summary>
    public static UIElement PasteCard(ErgonomicsPageModel model)
    {
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Text("Paste keys per app"));
        stack.Children.Add(Note("Apps not listed paste with Ctrl+V. Type text never touches the clipboard and falls back to Ctrl+V past 1,000 characters."));
        foreach (var rule in model.PasteRules)
        {
            var title = AppPasteModes.Parse(rule.Value) is { } mode ? AppPasteModes.Title(mode) : rule.Value;
            stack.Children.Add(InlineRow(rule.AppId, Buttons(Text(title), Button("Remove", () => model.RemovePasteRule(rule.AppId)))));
        }
        var app = Field("", "App id (notepad.exe or an app's AUMID)", "flash.settings.pasteApp");
        // Nothing is picked up front: the choices only report a change, so a preset pick could never be picked again.
        AppPasteMode? picked = null;
        var modes = Choices("pasteMode", AppPasteModes.Choices.Select(m => (AppPasteModes.Value(m), AppPasteModes.Title(m))).ToList(),
            "", v => picked = AppPasteModes.Parse(v), automationId: "flash.settings.pasteMode");
        stack.Children.Add(app);
        stack.Children.Add(ActionBar(
            modes,
            Button("Add", () =>
            {
                if (picked is { } mode)
                {
                    _ = model.SetPasteRule(app.Text, mode);
                }
            }, automationId: "flash.settings.pasteAdd")));
        stack.Children.Add(Error(model.ErrorOf("paste")));
        return Card(stack);
    }

    /// <summary>Advanced: window management.</summary>
    public static UIElement WindowsCard(ErgonomicsPageModel model)
    {
        var gaps = _gapChoices.Contains(model.ScreenGap) ? _gapChoices : _gapChoices.Append(model.ScreenGap).Order().ToArray();
        return Card(Row("Screen gap", Choices("screenGap", gaps.Select(g => (g.ToString(CultureInfo.InvariantCulture), $"{g} px")).ToList(),
            model.ScreenGap.ToString(CultureInfo.InvariantCulture), v => model.SetScreenGap(int.Parse(v, CultureInfo.InvariantCulture)), automationId: "flash.settings.screenGap"),
            model.ErrorOf("gap") is { } e ? Error(e) : Note("Space kept between placed windows and the screen's edges.")));
    }

    /// <summary>Advanced: Notes &amp; Tasks.</summary>
    public static UIElement NotesCard(ErgonomicsPageModel model) => Card(
        Row("Hide While Screen Sharing", Switch(model.NotesHideWhenSharing, "Hide While Screen Sharing", model.SetNotesHideWhenSharing, "flash.settings.notesHideSharing"),
            Note("The Notes window is left out of screen shares, recordings and screenshots.")),
        Row("Move Checked Tasks Down", Switch(model.NotesMoveCheckedDown, "Move Checked Tasks Down", model.SetNotesMoveCheckedDown, "flash.settings.notesMoveDown")),
        Row("Pinned notes in Root Search", Switch(model.NotesShowPinnedInRoot, "Pinned notes in Root Search", model.SetNotesShowPinnedInRoot, "flash.settings.notesPinnedRoot"),
            Error(model.ErrorOf("notes"))));

    private static UIElement TimeoutList(ErgonomicsPageModel model)
    {
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Text("Per-app timeouts"));
        foreach (var rule in model.AppTimeouts)
        {
            stack.Children.Add(InlineRow(rule.AppId, Buttons(Text($"{rule.Value} min"), Button("Remove", () => model.RemoveAppTimeout(rule.AppId)))));
        }
        var app = Field("", "App id", "flash.settings.timeoutApp");
        var minutes = Field("", "Minutes (1 to 1440)", "flash.settings.timeoutMinutes");
        stack.Children.Add(FieldsWithActions(
            app, new GridLength(2, GridUnitType.Star),
            minutes, new GridLength(1, GridUnitType.Star),
            Button("Add", () =>
            {
                if (int.TryParse(minutes.Text.Trim(), NumberStyles.None, CultureInfo.InvariantCulture, out var m))
                {
                    _ = model.SetAppTimeout(app.Text, m);
                }
            }, automationId: "flash.settings.timeoutAdd")));
        stack.Children.Add(Error(model.ErrorOf("timeouts")));
        return stack;
    }

    private static UIElement AppList(string title, IReadOnlyList<(string Id, string Caption)> apps, Action<string> remove, Action<string> add, string? error, string automationId)
    {
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Text(title));
        foreach (var (id, _) in apps)
        {
            stack.Children.Add(InlineRow(id, Button("Remove", () => remove(id))));
        }
        var field = Field("", "App id (notepad.exe or an app's AUMID)", automationId);
        stack.Children.Add(FieldWithActions(field, Button("Add", () => add(field.Text), automationId: automationId + ".add")));
        stack.Children.Add(Error(error));
        return stack;
    }
}
