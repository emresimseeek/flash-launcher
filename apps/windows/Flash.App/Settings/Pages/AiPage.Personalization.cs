using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Personalization &amp; Memory: the profile and the custom instruction, each saved a moment after typing stops
/// with a quiet Saved badge; the opt-in memories with their count, search, add, delete and clear; and clearing the
/// Quick AI history or every chat, each confirmed first.
/// </summary>
internal sealed partial class AiPage
{
    private readonly StackPanel _memoryRows = new();
    private TextBox? _profile;
    private TextBox? _system;
    private Border? _profileSaved;
    private Border? _systemSaved;
    private ToggleButton? _memorySwitch;
    private TextBox? _memorySearch;
    private TextBlock? _memoryCount;
    private TextBlock? _personalLine;
    private string _memoryShape = "";

    private void BuildPersonalization(StackPanel panel)
    {
        var s = _model.State;
        _profile = Multiline(s.Profile, "About you: your role, languages, how you like answers", "flash.settings.ai.profile");
        _profile.TextChanged += (_, _) =>
        {
            if (_profile.FocusState != FocusState.Unfocused)
            {
                _model.EditProfile(_profile.Text);
            }
        };
        _system = Multiline(s.SystemPrompt, "A custom instruction for every answer", "flash.settings.ai.system");
        _system.TextChanged += (_, _) =>
        {
            if (_system.FocusState != FocusState.Unfocused)
            {
                _model.EditSystemPrompt(_system.Text);
            }
        };
        _profileSaved = SavedBadge("flash.settings.ai.profile-saved");
        _systemSaved = SavedBadge("flash.settings.ai.system-saved");
        panel.Children.Add(Heading("Personalization"));
        panel.Children.Add(Card(
            Padded(Titled("Profile", _profileSaved), Note("Kept on this PC and added to what the model is told."), _profile),
            Padded(Titled("Custom Instruction", _systemSaved), Note("Saved a moment after you stop typing."), _system)));

        _memorySwitch = Switch(s.MemoryEnabled, "Use Memories", _model.SetMemoryEnabled, "flash.settings.ai.memory-enabled");
        _memorySearch = Field("", "Search memories", "flash.settings.ai.memory-search");
        _memorySearch.TextChanged += (_, _) =>
        {
            _memoryShape = "";
            RefreshPersonalization();
        };
        var add = Field("", "Something to remember, like I prefer metric units", "flash.settings.ai.memory-text");
        void Add()
        {
            if (_model.AddMemory(add.Text))
            {
                add.Text = "";
            }
        }
        add.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter)
            {
                e.Handled = true;
                Add();
            }
        };
        _memoryCount = new TextBlock { Style = StyleOf("SettingsNote"), VerticalAlignment = VerticalAlignment.Center };
        var addButton = Button("Add Memory", Add, primary: true, automationId: "flash.settings.ai.memory-add");
        addButton.MinWidth = FlashTokens.Settings.ControlMinWidth;
        var clearButton = Button("Clear All", () => _ = ConfirmAsync("Delete every memory?", "This cannot be undone.", "Delete All", () => _model.ClearMemories()),
            automationId: "flash.settings.ai.memory-clear");
        clearButton.MinWidth = FlashTokens.Settings.ControlMinWidth;
        panel.Children.Add(Heading("Memory"));
        panel.Children.Add(Card(
            Row("Use Memories", _memorySwitch, Note("Off by default. When on, the memories below go into every prompt. They stay on this PC.")),
            StackedRow("Add", null, FieldWithActions(add, addButton)),
            StackedRow("Saved", null, FieldWithActions(_memorySearch, _memoryCount, clearButton)),
            _memoryRows));

        _personalLine = StatusLine();
        panel.Children.Add(Heading("History"));
        panel.Children.Add(Card(
            Row("Quick AI History", Button("Clear History", () => _ = ConfirmAsync("Clear the Quick AI history?", "Every kept question and answer is deleted.", "Clear",
                () => _model.ClearQuickHistory()), automationId: "flash.settings.ai.history-clear"), Note("Questions and answers kept for Ctrl+Y in Quick AI.")),
            Row("AI Chats", Button("Delete All Chats", () => _ = ConfirmAsync("Delete every chat?", "Archived chats are deleted too. This cannot be undone.", "Delete All",
                () => _model.ClearChats()), automationId: "flash.settings.ai.chats-clear"), _personalLine)));
    }

    private static StackPanel Titled(string title, Border badge)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = SettingsLayout.ControlGap };
        row.Children.Add(Text(title, "SettingsBodyMedium"));
        row.Children.Add(badge);
        return row;
    }

    // A small badge that says the last edit was written; it shows after the delayed save, never while typing.
    private static Border SavedBadge(string automationId)
    {
        var badge = new Border
        {
            Visibility = Visibility.Collapsed,
            VerticalAlignment = VerticalAlignment.Center,
            CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius),
            Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
            Background = NotesLook.Brush("FlashBadgeNeutralBgBrush"),
            Child = NotesLook.Line("Saved", "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashBadgeNeutralFgBrush"),
        };
        AutomationProperties.SetAutomationId(badge, automationId);
        return badge;
    }

    private void RefreshPersonalization()
    {
        if (_profile is null)
        {
            return;
        }
        var s = _model.State;
        SetField(_profile, s.Profile);
        SetField(_system!, s.SystemPrompt);
        _profileSaved!.Visibility = _model.SavedField == "profile" ? Visibility.Visible : Visibility.Collapsed;
        _systemSaved!.Visibility = _model.SavedField == "system" ? Visibility.Visible : Visibility.Collapsed;
        SetSwitch(_memorySwitch!, s.MemoryEnabled);
        var memories = _model.MemoriesMatching(_memorySearch!.Text);
        _memoryCount!.Text = _model.Memories.Count == 1 ? "1 memory" : $"{_model.Memories.Count} memories";
        var shape = string.Join(',', memories.Select(m => m.Id));
        if (shape != _memoryShape)
        {
            _memoryShape = shape;
            _memoryRows.Children.Clear();
            foreach (var memory in memories)
            {
                _memoryRows.Children.Add(new Border { Style = StyleOf("SettingsDivider") });
                _memoryRows.Children.Add(MemoryRow(memory));
            }
        }
        var error = _model.ErrorOf("profile") ?? _model.ErrorOf("system") ?? _model.ErrorOf("memories") ?? _model.ErrorOf("history");
        SetLine(_personalLine!, error ?? $"{s.Counts.Chats} chat{(s.Counts.Chats == 1 ? "" : "s")} kept on this PC.",
            error is null ? "FlashTextSecondaryBrush" : "FlashStatusDangerBrush");
    }

    private Grid MemoryRow(AiMemory memory)
    {
        var delete = Button("Forget", () => _ = _model.DeleteMemory(memory.Id), automationId: $"flash.settings.ai.memory-delete.{memory.Id}");
        var row = Row(memory.Content, delete);
        if (RowTitle(row) is { } title)
        {
            title.TextWrapping = TextWrapping.Wrap;
        }
        return row;
    }

    private async Task ConfirmAsync(string title, string message, string action, Action confirmed)
    {
        if (XamlRoot is null)
        {
            return;
        }
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot,
            RequestedTheme = ActualTheme,
            Title = title,
            Content = message,
            PrimaryButtonText = action,
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Close,
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
        {
            confirmed();
        }
    }
}
