using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.AI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.AI;

/// <summary>The chat rail: New Thread, search, archived, and the chats grouped Pinned, Today, Yesterday,
/// Previous 7 Days and Older, each group folding under its header.</summary>
internal sealed partial class AiChatWindow
{
    private readonly TextBox _search;
    private readonly Button _archived;
    private readonly StackPanel _railRows = new() { Spacing = FlashTokens.Space.Xs };
    private readonly HashSet<string> _collapsedGroups = new(StringComparer.Ordinal);
    private bool _showArchived;

    private Grid BuildSidebar()
    {
        var side = new Grid
        {
            Background = NotesLook.Brush("FlashBgSidebarBrush"),
            Padding = new Thickness(FlashTokens.Space.S),
            RowSpacing = FlashTokens.Space.S,
        };
        foreach (var height in new[] { new GridLength(FlashTokens.Notes.ToolbarHeight), GridLength.Auto, new GridLength(1, GridUnitType.Star) })
        {
            side.RowDefinitions.Add(new RowDefinition { Height = height });
        }

        var newChat = Pill("flash.ai.chat.new", Symbol.Add, "New Thread", StartNewChat);
        var top = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _drag.Background = NotesLook.Brush("FlashBgSidebarBrush");
        Grid.SetColumn(newChat, 0);
        Grid.SetColumn(_drag, 1);
        Grid.SetColumn(_archived, 2);
        top.Children.Add(newChat);
        top.Children.Add(_drag);
        top.Children.Add(_archived);

        var railScroll = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = _railRows,
        };
        AutomationProperties.SetAutomationId(_railRows, "flash.ai.chat.list");

        UIElement[] rows = [top, _search, railScroll];
        for (var i = 0; i < rows.Length; i++)
        {
            Grid.SetRow((FrameworkElement)rows[i], i);
            side.Children.Add(rows[i]);
        }
        return side;
    }

    private void ReloadChats()
    {
        if (_isClosing)
        {
            return;
        }
        _chats = _ai.Chats(_showArchived, _search.Text);
        _railRows.Children.Clear();
        var now = DateTimeOffset.Now;
        var groups = _chats
            .GroupBy(c => c.Pinned ? "Pinned" : GroupOf(c.UpdatedAt, now))
            .OrderBy(g => GroupRank(g.Key));
        foreach (var group in groups)
        {
            var collapsed = _collapsedGroups.Contains(group.Key);
            _railRows.Children.Add(GroupHeader(group.Key, group.Count(), collapsed));
            if (collapsed)
            {
                continue;
            }
            foreach (var chat in group)
            {
                _railRows.Children.Add(BuildChatRow(chat));
            }
        }
        if (_chats.Count == 0)
        {
            var isFiltered = _search.Text.Trim().Length > 0;
            var emptyStack = new StackPanel
            {
                Spacing = FlashTokens.Space.Xs,
                HorizontalAlignment = HorizontalAlignment.Center,
                Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xl, FlashTokens.Space.M, FlashTokens.Space.M),
            };
            emptyStack.Children.Add(NotesLook.Glyph(
                isFiltered ? Symbol.Find : Symbol.Message,
                FlashTokens.Icon.Semantic.Size,
                "FlashTextTertiaryBrush"));
            var title = NotesLook.Line(
                isFiltered ? "No matching chats" : "No chats yet",
                "SettingsBodyMedium",
                FlashTokens.Font.Size.Footer,
                "FlashTextSecondaryBrush");
            title.HorizontalAlignment = HorizontalAlignment.Center;
            var hint = NotesLook.Line(
                isFiltered ? "Try a different search term." : "Start a new thread above.",
                "SettingsNote",
                FlashTokens.Font.Size.SectionHeader,
                "FlashTextTertiaryBrush");
            hint.HorizontalAlignment = HorizontalAlignment.Center;
            hint.TextAlignment = TextAlignment.Center;
            hint.TextWrapping = TextWrapping.Wrap;
            emptyStack.Children.Add(title);
            emptyStack.Children.Add(hint);
            _railRows.Children.Add(emptyStack);
        }
    }

    /// <summary>The rail group of a chat last changed at <paramref name="updatedMs"/>.</summary>
    internal static string GroupOf(long updatedMs, DateTimeOffset now)
    {
        var day = DateTimeOffset.FromUnixTimeMilliseconds(updatedMs).ToLocalTime().Date;
        var today = now.Date;
        return (today - day).Days switch
        {
            <= 0 => "Today",
            1 => "Yesterday",
            <= 7 => "Previous 7 Days",
            _ => "Older",
        };
    }

    private static int GroupRank(string group) => group switch
    {
        "Pinned" => 0,
        "Today" => 1,
        "Yesterday" => 2,
        "Previous 7 Days" => 3,
        _ => 4,
    };

    // A header folds its group; the count stays visible while it is folded.
    private Button GroupHeader(string label, int count, bool collapsed)
    {
        var face = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        face.Children.Add(NotesLook.Glyph(collapsed ? Symbol.Add : Symbol.Remove, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));
        face.Children.Add(NotesLook.Line(label.ToUpperInvariant(), "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));
        if (collapsed)
        {
            face.Children.Add(NotesLook.Line($"{count}", "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));
        }
        var header = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
            Margin = new Thickness(0, FlashTokens.Space.S, 0, 0),
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Content = face,
        };
        AutomationProperties.SetAutomationId(header, $"flash.ai.chat.group.{label.Replace(' ', '-').ToLowerInvariant()}");
        AutomationProperties.SetName(header, collapsed ? $"Show {label}" : $"Hide {label}");
        header.Click += (_, _) =>
        {
            if (!_collapsedGroups.Remove(label))
            {
                _ = _collapsedGroups.Add(label);
            }
            ReloadChats();
        };
        return header;
    }

    private Border BuildChatRow(AiChat chat)
    {
        var selected = string.Equals(chat.Id, _chatId, StringComparison.Ordinal);
        var restingBg = NotesLook.Brush(selected ? "FlashFillSelectedBrush" : "FlashBgSidebarBrush");
        var hoverBg = NotesLook.Brush("FlashFillHoverBrush");

        var grid = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var textStack = new StackPanel { Spacing = 0 };
        var titleLine = NotesLook.Line(
            chat.Title,
            selected ? "SettingsBodyMedium" : "SettingsBody",
            FlashTokens.Font.Size.Footer,
            chat.Archived ? "FlashTextTertiaryBrush" : "FlashTextPrimaryBrush");
        titleLine.TextTrimming = TextTrimming.CharacterEllipsis;
        titleLine.MaxLines = 1;
        textStack.Children.Add(titleLine);
        textStack.Children.Add(NotesLook.Line(Caption(chat), "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));

        var selectBtn = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = textStack,
            // The style fixes a footer button's height; a row is as tall as its title and caption.
            Height = double.NaN,
        };
        AutomationProperties.SetName(selectBtn, chat.Title);
        selectBtn.Click += (_, _) =>
        {
            _chatId = chat.Id;
            CancelEdit();
            ReloadChats();
            LoadChat();
        };
        grid.Children.Add(selectBtn);

        var actions = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        actions.Children.Add(IconPill($"flash.ai.chat.row.pin.{chat.Id}", chat.Pinned ? Symbol.UnPin : Symbol.Pin, chat.Pinned ? "Unpin Chat" : "Pin Chat", () =>
        {
            _ = _ai.PinChat(chat.Id, !chat.Pinned);
            ReloadChats();
            if (_chatId == chat.Id)
            {
                LoadChat();
            }
        }));
        actions.Children.Add(IconPill($"flash.ai.chat.row.del.{chat.Id}", Symbol.Delete, "Delete Chat", () =>
        {
            if (_ai.DeleteChat(chat.Id))
            {
                if (_chatId == chat.Id)
                {
                    _chatId = "";
                }
                ReloadChats();
                LoadChat();
            }
        }));
        Grid.SetColumn(actions, 1);
        grid.Children.Add(actions);

        // The selection is a neutral fill and a thin accent bar at the left edge, never an accent block.
        var bar = new Border
        {
            Width = FlashTokens.Page.QuoteBarWidth,
            CornerRadius = new CornerRadius(FlashTokens.Page.QuoteBarWidth),
            Margin = new Thickness(0, FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs),
            Background = selected ? NotesLook.Brush("FlashAccentFillBrush") : null,
        };
        var framed = new Grid { ColumnSpacing = FlashTokens.Space.S };
        framed.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        framed.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(grid, 1);
        framed.Children.Add(bar);
        framed.Children.Add(grid);
        var row = new Border
        {
            Background = restingBg,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Padding = new Thickness(0, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            Child = framed,
        };
        if (selected)
        {
            AutomationProperties.SetItemStatus(row, "Selected");
        }
        row.PointerEntered += (_, _) =>
        {
            if (!selected)
            {
                row.Background = hoverBg;
            }
            actions.Visibility = Visibility.Visible;
        };
        row.PointerExited += (_, _) =>
        {
            row.Background = restingBg;
            actions.Visibility = Visibility.Collapsed;
        };
        return row;
    }

    private void PaintArchived()
    {
        _archived.Content = NotesLook.Face(Symbol.Library, null, _showArchived ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(_archived, _showArchived, "FlashFillControlBrush");
    }

    private static string Caption(AiChat chat)
    {
        var provider = AiValues.IsCliProvider(chat.Provider) ? AiValues.CliDisplayName(chat.Provider) : chat.Model;
        return chat.Archived ? $"{provider} · Archived" : provider;
    }
}
