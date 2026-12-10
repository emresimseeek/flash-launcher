using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Flash.App.Launcher;

/// <summary>
/// Renders pushed plugin pages (<see cref="PageKind.Detail"/>, <see cref="PageKind.Reading"/>,
/// <see cref="PageKind.Form"/>) and the Agenda plugin block layout (<see cref="BlockLayoutKind.Agenda"/>) inside <see cref="LauncherWindow"/> using only shared
/// design tokens and styles.
/// </summary>
internal sealed class PluginPageHost
{
    private readonly ScrollViewer _scroll;
    private readonly StackPanel _body;

    public PluginPageHost()
    {
        _body = new StackPanel
        {
            Spacing = FlashTokens.Space.S,
            Padding = new Thickness(
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Space.S,
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Space.M),
        };
        _scroll = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = _body,
        };
        AutomationProperties.SetAutomationId(_scroll, "flash.plugin.surface");
    }

    /// <summary>The root element placed inside <c>LauncherWindow</c>'s plugin surface slot.</summary>
    public UIElement Root => _scroll;

    /// <summary>Renders a pushed plugin page (Detail, Reading, or Form).</summary>
    public void RenderPage(
        PluginPageModel page,
        Action<uint> onActivateAction,
        Action onBack)
    {
        _body.Children.Clear();
        if (!page.IsOpen || page.Info is not { } info)
        {
            return;
        }

        // Header bar: Back button (Esc) + page kind label.
        var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        header.Children.Add(SettingsUi.Button("Back", onBack, automationId: "flash.plugin.page.back"));
        header.Children.Add(SettingsUi.Text(
            $"{page.PluginId} ({info.Kind})",
            "SettingsHeading",
            "flash.plugin.page.title"));
        _body.Children.Add(header);

        if (page.StatusLine is { Length: > 0 } status)
        {
            _body.Children.Add(SettingsUi.Note(status));
        }
        if (page.ErrorLine is { Length: > 0 } error)
        {
            _body.Children.Add(SettingsUi.Error(error, "flash.plugin.page.error"));
        }

        if (info.Kind == PageKind.Form)
        {
            RenderForm(page);
        }
        else
        {
            RenderDocument(page.Document);
        }

        if (page.Actions.Count > 0)
        {
            var actionRow = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = SettingsLayout.ControlGap,
            };
            for (var i = 0; i < page.Actions.Count; i++)
            {
                var action = page.Actions[i];
                var pick = (uint)i;
                actionRow.Children.Add(SettingsUi.Button(
                    action.Title,
                    () => onActivateAction(pick),
                    primary: i == 0));
            }
            _body.Children.Add(actionRow);
        }
    }

    /// <summary>
    /// Renders an Agenda plugin result block, under its hero banner when the core names one; grid and
    /// dashboard blocks go to <see cref="PluginGridHost"/>.
    /// </summary>
    public void RenderBlockLayout(
        SearchSession session,
        PluginHeroBanner hero,
        Action<int> onPickRow)
    {
        _body.Children.Clear();
        if (session.Block is not { Count: > 0 } block)
        {
            hero.Clear();
            return;
        }
        if (session.LayoutInfo.Kind == BlockLayoutKind.Agenda)
        {
            if (hero.Show(session, onPickRow))
            {
                _body.Children.Add(hero.Root);
            }
            if (session.PluginHeroRow >= 0)
            {
                RenderAgendaUnderHero(block, session.LayoutRecords, session.Selection, session.PluginHeroRow, onPickRow);
            }
            else
            {
                RenderAgenda(block, session.LayoutRecords, session.Selection, onPickRow);
            }
        }
    }

    /// <summary>Clears any rendered plugin surface content.</summary>
    public void Clear() => _body.Children.Clear();

    private void RenderDocument(IReadOnlyList<DocRun> runs) => SettingsUi.Document(_body, runs);

    // Each field is drawn by its kind from the core's field records, never from position: option records
    // fold into their field, a secret never shows as text, and the core's errors and suggestions sit under
    // the field they name.
    private void RenderForm(PluginPageModel page)
    {
        if (page.FormTitle.Length > 0)
        {
            _body.Children.Add(SettingsUi.Heading(page.FormTitle));
        }
        var rows = new List<UIElement>();
        foreach (var field in page.Fields)
        {
            rows.Add(FieldRow(page, field));
        }
        if (rows.Count > 0)
        {
            _body.Children.Add(SettingsUi.Card([.. rows]));
        }
        var title = page.SubmitTitle.Length > 0 ? page.SubmitTitle : "Submit";
        var submit = SettingsUi.Button(
            page.IsSubmitting ? PluginPageModel.SendingLine : title,
            () => _ = page.SubmitForm(),
            primary: true,
            automationId: "flash.plugin.form.submit");
        submit.IsEnabled = !page.IsSubmitting;
        _body.Children.Add(SettingsUi.Buttons(submit));
    }

    private static Grid FieldRow(PluginPageModel page, PageFormField field)
    {
        var value = page.FormValues.GetValueOrDefault(field.Id, "");
        var label = field.Title.Length > 0 ? field.Title : field.Id;
        if (!field.IsInput)
        {
            return SettingsUi.Row(label, null, SettingsUi.Note(value.Length > 0 ? value : field.Hint));
        }
        var under = new StackPanel { Spacing = FlashTokens.Space.Xs };
        if (page.FieldError(field.FieldNo) is { } error)
        {
            under.Children.Add(SettingsUi.Error(error));
        }
        foreach (var (name, suggested) in page.Suggestions(field.FieldNo))
        {
            var text = name.Length == 0 || name == suggested ? suggested : $"{name} <{suggested}>";
            under.Children.Add(SettingsUi.Link(text, () => page.SetFormValue(field.Id, PluginPageModel.WithSuggestion(value, suggested))));
        }
        return SettingsUi.Row(label, FieldControl(page, field, value), under.Children.Count > 0 ? under : null);
    }

    private static UIElement FieldControl(PluginPageModel page, PageFormField field, string value) => field.Kind switch
    {
        PageFieldKind.Password => SecretBox(page, field, value),
        PageFieldKind.Toggle => SettingsUi.Switch(value is "1" || string.Equals(value, "true", StringComparison.OrdinalIgnoreCase), field.Title, isOn => page.SetFormValue(field.Id, isOn ? "1" : "0")),
        PageFieldKind.Choice => ChoiceBox(page, field, value),
        PageFieldKind.Tags => TagBoxes(page, field, value),
        PageFieldKind.TextArea or PageFieldKind.Recipients or PageFieldKind.Attachments or PageFieldKind.FilePicker => TextField(page, field, value, isMultiLine: true),
        _ => TextField(page, field, value, isMultiLine: false),
    };

    private static PasswordBox SecretBox(PluginPageModel page, PageFormField field, string value)
    {
        var secret = new PasswordBox { Password = value, PlaceholderText = field.Hint, MinWidth = FlashTokens.Settings.ControlMinWidth };
        AutomationProperties.SetName(secret, field.Title);
        secret.PasswordChanged += (_, _) => page.SetFormValue(field.Id, secret.Password);
        return secret;
    }

    private static TextBox TextField(PluginPageModel page, PageFormField field, string value, bool isMultiLine)
    {
        var box = SettingsUi.Field(value, field.Hint);
        AutomationProperties.SetName(box, field.Title);
        if (isMultiLine)
        {
            box.AcceptsReturn = true;
            box.TextWrapping = TextWrapping.Wrap;
        }
        box.TextChanged += (_, _) => page.SetFormValue(field.Id, box.Text);
        box.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter
                && (Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
                    & Windows.UI.Core.CoreVirtualKeyStates.Down) != 0)
            {
                e.Handled = true;
                _ = page.SubmitForm();
            }
        };
        return box;
    }

    private static ComboBox ChoiceBox(PluginPageModel page, PageFormField field, string value)
    {
        var box = new ComboBox { PlaceholderText = field.Hint, MinWidth = FlashTokens.Settings.ControlMinWidth };
        AutomationProperties.SetName(box, field.Title);
        for (var i = 0; i < field.Options.Count; i++)
        {
            box.Items.Add(field.Options[i].Label);
            if (field.Options[i].Value == value)
            {
                box.SelectedIndex = i;
            }
        }
        // Subscribed after the first selection, so drawing the value never sends it back.
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedIndex >= 0 && box.SelectedIndex < field.Options.Count)
            {
                page.SetFormValue(field.Id, field.Options[box.SelectedIndex].Value);
            }
        };
        return box;
    }

    // Tags are sent as the picked option values, one per line, in the options' order.
    private static StackPanel TagBoxes(PluginPageModel page, PageFormField field, string value)
    {
        var picked = value.Split('\n', StringSplitOptions.RemoveEmptyEntries).ToHashSet(StringComparer.Ordinal);
        var boxes = new StackPanel { Spacing = FlashTokens.Space.Xs };
        AutomationProperties.SetName(boxes, field.Title);
        foreach (var (option, label) in field.Options)
        {
            var box = new CheckBox { Content = label, IsChecked = picked.Contains(option) };
            box.Click += (_, _) =>
            {
                if (box.IsChecked == true)
                {
                    _ = picked.Add(option);
                }
                else
                {
                    _ = picked.Remove(option);
                }
                page.SetFormValue(field.Id, string.Join('\n', field.Options.Select(o => o.Value).Where(picked.Contains)));
            };
            boxes.Children.Add(box);
        }
        return boxes;
    }

    private void RenderAgenda(
        IRowBlock block,
        IReadOnlyList<LayoutRecord> records,
        int selected,
        Action<int> onPickRow)
    {
        var sectionRows = new List<UIElement>();
        void FlushSection()
        {
            if (sectionRows.Count > 0)
            {
                _body.Children.Add(SettingsUi.Card([.. sectionRows]));
                sectionRows.Clear();
            }
        }

        if (records.Count == 0)
        {
            for (var i = 0; i < block.Count; i++)
            {
                var rec = block.Record(i);
                var idx = i;
                sectionRows.Add(AgendaRow(rec, idx == selected, () => onPickRow(idx)));
            }
            FlushSection();
            return;
        }

        foreach (var layout in records)
        {
            if (layout.Kind == LayoutRecordKind.Section)
            {
                FlushSection();
                if (layout.Text.Length > 0)
                {
                    _body.Children.Add(SettingsUi.Heading(layout.Text));
                }
            }
            else if (layout.Kind == LayoutRecordKind.Item && layout.Row < (uint)block.Count)
            {
                var idx = (int)layout.Row;
                var rec = block.Record(idx);
                sectionRows.Add(AgendaRow(rec, idx == selected, () => onPickRow(idx)));
            }
        }
        FlushSection();
    }

    // Under a hero the days come from the core's section counts, each over its own items, and every day
    // keeps its heading, empty ones included; the hero row is left out, as the banner above shows it.
    private void RenderAgendaUnderHero(
        IRowBlock block,
        IReadOnlyList<LayoutRecord> records,
        int selected,
        int heroRow,
        Action<int> onPickRow)
    {
        var dayRows = new List<UIElement>();
        void FlushDay()
        {
            if (dayRows.Count > 0)
            {
                _body.Children.Add(SettingsUi.Card([.. dayRows]));
                dayRows.Clear();
            }
        }

        foreach (var line in AgendaLines.Of(records, block.Count, heroRow))
        {
            if (line.IsHeading)
            {
                FlushDay();
                if (line.Text.Length > 0)
                {
                    _body.Children.Add(SettingsUi.Heading(line.Text));
                }
                continue;
            }
            var idx = line.Row;
            dayRows.Add(AgendaRow(block.Record(idx), idx == selected, () => onPickRow(idx)));
        }
        FlushDay();
    }

    private static UIElement AgendaRow(ResultRecord rec, bool isSelected, Action onClick)
    {
        var under = rec.Subtitle.Length > 0 ? SettingsUi.Note(rec.Subtitle) : null;
        var pick = SettingsUi.Button("Select", onClick, primary: isSelected);
        return SettingsUi.Row(rec.Title, pick, under);
    }
}
