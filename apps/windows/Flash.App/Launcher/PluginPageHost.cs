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

    private void RenderDocument(IReadOnlyList<DocRun> runs)
    {
        if (runs.Count == 0)
        {
            _body.Children.Add(SettingsUi.Note("No content"));
            return;
        }

        var currentBlock = uint.MaxValue;
        var currentKind = (ushort)0;
        var paragraph = new List<string>();

        void Flush()
        {
            if (paragraph.Count == 0)
            {
                return;
            }
            var joined = string.Concat(paragraph).TrimEnd();
            paragraph.Clear();
            if (joined.Length == 0)
            {
                return;
            }
            // DocRun.Block: 1 = heading, 3 = code block, 5 = metadata/key-value, others = body/list.
            var style = currentKind switch
            {
                1 => "SettingsHeading",
                5 => "SettingsNote",
                _ => "SettingsBody",
            };
            var text = SettingsUi.Text(joined, style);
            text.TextWrapping = TextWrapping.Wrap;
            if (currentKind == 3)
            {
                _body.Children.Add(SettingsUi.Card(new Border
                {
                    Padding = new Thickness(SettingsLayout.FieldPadding),
                    Child = text,
                }));
            }
            else
            {
                _body.Children.Add(text);
            }
        }

        foreach (var run in runs)
        {
            if (run.BlockNo != currentBlock)
            {
                Flush();
                currentBlock = run.BlockNo;
                currentKind = run.Block;
            }
            if (run.Text.Length > 0)
            {
                paragraph.Add(run.Text);
            }
        }
        Flush();
    }

    private void RenderForm(PluginPageModel page)
    {
        var rows = new List<UIElement>();
        foreach (var rec in page.Form)
        {
            if (rec.Id.Length == 0)
            {
                if (rec.Title.Length > 0)
                {
                    rows.Add(SettingsUi.Row(rec.Title, null, rec.Hint.Length > 0 ? SettingsUi.Note(rec.Hint) : null));
                }
                continue;
            }

            var current = page.FormValues.TryGetValue(rec.Id, out var val) ? val : rec.Value;
            UIElement control;
            // FormRecord.FieldKind: 1 = text, 2 = textarea, 3 = password, 4 = toggle, 5 = dropdown.
            switch (rec.FieldKind)
            {
                case 3:
                    var pwd = new PasswordBox
                    {
                        Password = current,
                        PlaceholderText = rec.Hint,
                        MinWidth = FlashTokens.Settings.ControlMinWidth,
                    };
                    pwd.PasswordChanged += (_, _) => page.SetFormValue(rec.Id, pwd.Password);
                    control = pwd;
                    break;
                case 4:
                    var on = string.Equals(current, "true", StringComparison.OrdinalIgnoreCase);
                    control = SettingsUi.Switch(on, rec.Title, isOn => page.SetFormValue(rec.Id, isOn ? "true" : "false"));
                    break;
                case 2:
                    var area = SettingsUi.Field(current, rec.Hint);
                    area.AcceptsReturn = true;
                    area.TextWrapping = TextWrapping.Wrap;
                    area.TextChanged += (_, _) => page.SetFormValue(rec.Id, area.Text);
                    control = area;
                    break;
                default:
                    var field = SettingsUi.Field(current, rec.Hint);
                    field.TextChanged += (_, _) => page.SetFormValue(rec.Id, field.Text);
                    field.KeyDown += (_, e) =>
                    {
                        if (e.Key == VirtualKey.Enter
                            && (Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
                                & Windows.UI.Core.CoreVirtualKeyStates.Down) != 0)
                        {
                            e.Handled = true;
                            _ = page.SubmitForm();
                        }
                    };
                    control = field;
                    break;
            }
            var label = rec.Title.Length > 0 ? rec.Title : rec.Id;
            rows.Add(SettingsUi.Row(label, control));
        }

        if (rows.Count > 0)
        {
            _body.Children.Add(SettingsUi.Card([.. rows]));
        }

        _body.Children.Add(SettingsUi.Buttons(
            SettingsUi.Button("Submit", () => _ = page.SubmitForm(), primary: true, automationId: "flash.plugin.form.submit")));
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
