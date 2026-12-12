using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Notes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App.Notes;

/// <summary>The tasks tab: the quick-add bar with its pickers, the filter pills and the task rows.</summary>
internal sealed partial class NotesWindow
{
    private static readonly FlashTaskPriorityLevel[] _priorityOrder =
        [FlashTaskPriorityLevel.None, FlashTaskPriorityLevel.Low, FlashTaskPriorityLevel.Medium, FlashTaskPriorityLevel.High];

    private readonly Grid _tasksPane = new();
    private readonly TextBox _quickAdd = new();
    private string? _taskRowsKey;
    private string? _filtersKey;
    private readonly DropDownButton _priorityPicker = new();
    private readonly DropDownButton _duePicker = new();
    private readonly Button _addButton = new();
    private readonly StackPanel _filters = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly StackPanel _taskRows = new() { Spacing = FlashTokens.Space.Xs };
    private readonly ScrollViewer _taskScroller = new();
    private readonly TextBlock _noTasks = NotesLook.Line("", "SettingsBody", FlashTokens.Font.Size.Body, "FlashTextSecondaryBrush");

    private void BuildTasksParts()
    {
        _tasksPane.Background = NotesLook.Brush("FlashBgWindowBrush");
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star) })
        {
            _tasksPane.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        var filterBar = new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            Child = _filters,
        };
        _taskRows.Margin = new Thickness(FlashTokens.Space.M);
        _taskScroller.Content = _taskRows;
        _noTasks.HorizontalAlignment = HorizontalAlignment.Center;
        FrameworkElement[] parts = [BuildQuickAddBar(), NotesLook.Hairline(isVertical: false), filterBar, NotesLook.Hairline(isVertical: false), _taskScroller];
        for (var i = 0; i < parts.Length; i++)
        {
            Grid.SetRow(parts[i], i);
            _tasksPane.Children.Add(parts[i]);
        }
        Grid.SetRow(_noTasks, parts.Length - 1);
        _tasksPane.Children.Add(_noTasks);
    }

    private Grid BuildQuickAddBar()
    {
        var bar = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
        };
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (var i = 0; i < 3; i++)
        {
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        }
        Prepare(_priorityPicker, "flash.tasks.quick-add-priority", "Priority");
        Prepare(_duePicker, "flash.tasks.quick-add-due", "Due");
        _priorityPicker.Flyout = PriorityMenu("", _model.SetQuickAddPriority);
        _duePicker.Flyout = DueMenu();
        _addButton.Style = SettingsUi.StyleOf("SettingsPrimaryButton");
        _addButton.Content = "Add";
        _addButton.IsEnabled = false;
        _addButton.VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetAutomationId(_addButton, "flash.tasks.quick-add-submit");
        _addButton.Click += (_, _) => SubmitQuickAdd();
        FrameworkElement[] parts = [BuildQuickAddField(), _priorityPicker, _duePicker, _addButton];
        for (var i = 0; i < parts.Length; i++)
        {
            Grid.SetColumn(parts[i], i);
            bar.Children.Add(parts[i]);
        }
        return bar;
    }

    private Border BuildQuickAddField()
    {
        _quickAdd.Style = SettingsUi.StyleOf("SettingsTextBox");
        _quickAdd.PlaceholderText = "Add a task (!high, !med, today, tomorrow, YYYY-MM-DD)…";
        _quickAdd.FontSize = FlashTokens.Font.Size.Body;
        _quickAdd.Background = NotesLook.Brush("FlashFillFieldBrush");
        _quickAdd.BorderThickness = new Thickness(0);
        _quickAdd.VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetAutomationId(_quickAdd, "flash.tasks.quick-add");
        AutomationProperties.SetName(_quickAdd, "Add a task");
        _quickAdd.TextChanged += (_, _) =>
        {
            _model.SetQuickAddText(_quickAdd.Text);
            _addButton.IsEnabled = _quickAdd.Text.Trim().Length > 0;
        };
        _quickAdd.PreviewKeyDown += OnQuickAddKey;
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(_quickAdd, 1);
        row.Children.Add(NotesLook.Glyph(Symbol.Add, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"));
        row.Children.Add(_quickAdd);
        return new Border
        {
            Height = FlashTokens.Notes.QuickAddHeight,
            Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Background = NotesLook.Brush("FlashFillFieldBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Child = row,
        };
    }

    // The quick-add field's own keys: Enter adds the line, the arrows step through the tasks.
    private void OnQuickAddKey(object sender, KeyRoutedEventArgs e)
    {
        if (_isComposing)
        {
            return;
        }
        switch (e.Key)
        {
            case VirtualKey.Enter:
                SubmitQuickAdd();
                e.Handled = true;
                break;
            case VirtualKey.Down or VirtualKey.Up:
                _ = _model.SelectAdjacentTask(e.Key == VirtualKey.Down ? 1 : -1);
                e.Handled = true;
                break;
            default:
                break;
        }
    }

    private void SubmitQuickAdd()
    {
        _model.SetQuickAddText(_quickAdd.Text);
        _model.AddTaskFromQuickAdd();
        FocusField(NotesFocus.QuickAdd);
    }

    private static void Prepare(DropDownButton picker, string automationId, string name)
    {
        picker.VerticalAlignment = VerticalAlignment.Center;
        picker.IsTabStop = false;
        picker.Background = NotesLook.Brush("FlashBgElevatedBrush");
        picker.BorderBrush = NotesLook.Brush("FlashBgElevatedBrush");
        AutomationProperties.SetAutomationId(picker, automationId);
        AutomationProperties.SetName(picker, name);
    }

    private static MenuFlyout PriorityMenu(string prefix, Action<FlashTaskPriorityLevel> choose)
    {
        var menu = new MenuFlyout();
        foreach (var level in _priorityOrder)
        {
            var item = new MenuFlyoutItem { Text = prefix + NotesText.PriorityName(level) };
            item.Click += (_, _) => choose(level);
            menu.Items.Add(item);
        }
        return menu;
    }

    private MenuFlyout DueMenu()
    {
        var menu = new MenuFlyout();
        foreach (var (title, due) in new (string, Func<string>)[] { ("No Due Date", () => ""), ("Today", () => _model.Today), ("Tomorrow", () => _model.Tomorrow) })
        {
            var item = new MenuFlyoutItem { Text = title };
            item.Click += (_, _) => _model.SetQuickAddDueDate(due());
            menu.Items.Add(item);
        }
        return menu;
    }

    private Grid RenderTasks()
    {
        // The model holds exactly what was typed here, so an Esc or an add that empties it always shows.
        Sync(_quickAdd, _model.QuickAddText, isTrimmedOnSave: false);
        _addButton.IsEnabled = _model.QuickAddText.Trim().Length > 0;
        var priority = _model.QuickAddPriority;
        _priorityPicker.Content = NotesLook.Line(priority == FlashTaskPriorityLevel.None ? "Priority" : NotesText.PriorityName(priority),
            "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
        var due = _model.QuickAddDueDate;
        _duePicker.Content = NotesLook.Line(due.Length == 0 ? "Due" : due, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
        RenderFilters();
        var tasks = _model.FilteredTasks;
        var key = _model.TaskRowsKey;
        if (key != _taskRowsKey)
        {
            _taskRowsKey = key;
            _taskRows.Children.Clear();
            foreach (var task in tasks)
            {
                _taskRows.Children.Add(TaskRow(task));
            }
        }
        _taskScroller.Visibility = tasks.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        _noTasks.Visibility = tasks.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        _noTasks.Text = $"No tasks in {FilterTitle(_model.Filter)}";
        return _tasksPane;
    }

    private void RenderFilters()
    {
        var key = _model.FiltersKey;
        if (key == _filtersKey)
        {
            return;
        }
        _filtersKey = key;
        _filters.Children.Clear();
        foreach (var filter in NotesWindowModel.FilterOrder)
        {
            var isSelected = _model.Filter == filter;
            var title = FilterTitle(filter);
            var label = $"{title} ({_model.TaskCount(filter)})";
            var pill = NotesLook.Pill($"flash.tasks.filter.{title.ToLowerInvariant()}", label, () => _model.SetFilter(filter));
            pill.Content = NotesLook.Line(label, isSelected ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.Footer,
                isSelected ? "FlashTextPrimaryBrush" : "FlashTextSecondaryBrush");
            NotesLook.Paint(pill, isSelected, "FlashBgWindowBrush");
            _filters.Children.Add(pill);
        }
        _filters.Children.Add(MoveCheckedDownPill());
    }

    private static string FilterTitle(TaskFilter filter) => filter switch
    {
        TaskFilter.Today => "Today",
        TaskFilter.Upcoming => "Upcoming",
        TaskFilter.Completed => "Completed",
        _ => "All",
    };

    private Grid TaskRow(FlashTaskItem task)
    {
        var isFocused = _model.FocusedTaskId == task.Id;
        var rest = isFocused ? "FlashFillSelectedBrush" : "FlashBgCardBrush";
        var row = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
            MinHeight = FlashTokens.Notes.TaskRowHeight,
            Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Background = NotesLook.Brush(rest),
            BorderBrush = NotesLook.Brush(isFocused ? "FlashStrokeControlBrush" : rest),
        };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (var i = 0; i < 4; i++)
        {
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        }
        var tools = TaskTools(task);
        tools.Visibility = isFocused ? Visibility.Visible : Visibility.Collapsed;
        FrameworkElement?[] parts = [TaskCheck(task), TaskText(task), DueLabel(task), PriorityBadge(task.Priority), tools];
        for (var i = 0; i < parts.Length; i++)
        {
            if (parts[i] is { } part)
            {
                Grid.SetColumn(part, i);
                row.Children.Add(part);
            }
        }
        row.Tapped += (_, _) => _model.FocusTask(task.Id);
        row.PointerEntered += (_, _) =>
        {
            tools.Visibility = Visibility.Visible;
            row.Background = NotesLook.Brush(isFocused ? rest : "FlashFillHoverBrush");
        };
        row.PointerExited += (_, _) =>
        {
            tools.Visibility = isFocused ? Visibility.Visible : Visibility.Collapsed;
            row.Background = NotesLook.Brush(rest);
        };
        AutomationProperties.SetAutomationId(row, $"flash.tasks.row.{task.Id}");
        AutomationProperties.SetName(row, task.Title);
        return row;
    }

    private CheckBox TaskCheck(FlashTaskItem task)
    {
        var check = new CheckBox
        {
            IsChecked = task.IsCompleted,
            MinWidth = 0,
            Padding = new Thickness(0),
            IsTabStop = false,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(check, task.IsCompleted ? "Reopen Task" : "Complete Task");
        check.Click += (_, _) =>
        {
            _model.FocusTask(task.Id);
            _model.ToggleTask(task.Id);
        };
        return check;
    }

    private static StackPanel TaskText(FlashTaskItem task)
    {
        var text = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        var title = NotesLook.Line(task.Title, "SettingsBody", FlashTokens.Font.Size.Body, task.IsCompleted ? "FlashTextTertiaryBrush" : "FlashTextPrimaryBrush");
        if (task.IsCompleted)
        {
            title.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
        }
        text.Children.Add(title);
        if (task.Notes.Length > 0)
        {
            text.Children.Add(NotesLook.Line(task.Notes, "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
        }
        return text;
    }

    private TextBlock? DueLabel(FlashTaskItem task)
    {
        if (task.DueDate.Length == 0)
        {
            return null;
        }
        var today = _model.Today;
        var isOverdue = !task.IsCompleted && string.CompareOrdinal(task.DueDate, today) < 0;
        return NotesLook.Line(task.DueDate == today ? "Today" : task.DueDate, "SettingsNote", FlashTokens.Font.Size.Keycap,
            isOverdue ? "FlashStatusDangerBrush" : "FlashTextSecondaryBrush");
    }

    // The badge pairs stand in for the Mac's status colour at a fixed opacity.
    private static Border? PriorityBadge(FlashTaskPriorityLevel priority)
    {
        var tone = priority switch
        {
            FlashTaskPriorityLevel.High => "Danger",
            FlashTaskPriorityLevel.Medium => "Accent",
            FlashTaskPriorityLevel.Low => "Neutral",
            _ => null,
        };
        if (tone is null)
        {
            return null;
        }
        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            CornerRadius = new CornerRadius(FlashTokens.Notes.BadgeRadius),
            Background = NotesLook.Brush($"FlashBadge{tone}BgBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            Child = NotesLook.Line(NotesText.PriorityName(priority), "SettingsNote", FlashTokens.Font.Size.Keycap, $"FlashBadge{tone}FgBrush"),
        };
    }

    private StackPanel TaskTools(FlashTaskItem task)
    {
        var more = NotesLook.Pill($"flash.tasks.row-more.{task.Id}", "More", () => { });
        more.Content = NotesLook.Glyph(Symbol.More, FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        NotesLook.Paint(more, isActive: false, "FlashFillHoverBrush");
        var menu = PriorityMenu("Priority: ", level => _model.SetTaskPriority(task.Id, level));
        menu.Items.Add(new MenuFlyoutSeparator());
        foreach (var (title, due) in new (string, Func<string>)[] { ("Due Today", () => _model.Today), ("Due Tomorrow", () => _model.Tomorrow), ("Clear Due Date", () => "") })
        {
            var item = new MenuFlyoutItem { Text = title };
            item.Click += (_, _) => _model.SetTaskDueDate(task.Id, due());
            menu.Items.Add(item);
        }
        more.Flyout = menu;
        var trash = NotesLook.Pill($"flash.tasks.row-delete.{task.Id}", "Delete Task", () => _model.DeleteTask(task.Id));
        trash.Content = NotesLook.Glyph(Symbol.Delete, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        NotesLook.Paint(trash, isActive: false, "FlashFillHoverBrush");
        var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        tools.Children.Add(more);
        tools.Children.Add(trash);
        return tools;
    }
}
