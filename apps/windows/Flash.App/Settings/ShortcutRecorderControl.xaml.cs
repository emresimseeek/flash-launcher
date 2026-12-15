using Flash.Kit.HotKey;
using Flash.Kit.Settings;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.Settings;

/// <summary>
/// The recorder: a click starts listening (every Flash hotkey is off meanwhile) and a second click stops
/// it, the next combo is taken from the key events, Esc cancels, Backspace or Delete clears; losing focus
/// cancels. A clearable one carries a one-click clear button beside it while a combo is set and it is not
/// recording.
/// </summary>
internal sealed partial class ShortcutRecorderControl : UserControl
{
    private readonly ShortcutRecorder _recorder;
    private readonly Button? _clear;
    private readonly TextBlock? _empty;
    private readonly string? _emptyText;
    private Combo? _combo;
    private bool _revealed;

    /// <summary>A combo was taken; the page writes it and returns the line to show, or null.</summary>
    public Func<Combo, string?>? Taken { get; set; }

    /// <summary>Backspace, Delete or the clear button: the page clears the shortcut.</summary>
    public Action? Cleared { get; set; }

    /// <summary>A recorder for <paramref name="combo"/>. A <paramref name="faceStyle"/> replaces the secondary button's
    /// look; with an <paramref name="emptyText"/> and no combo, the face shows that quiet call to record while
    /// <see cref="Reveal"/> is on and a dash otherwise, in place of a "None" keycap.</summary>
    public ShortcutRecorderControl(ShortcutRecorder recorder, Combo? combo, string automationId, string label, bool isClearable = false,
        string? faceStyle = null, string? emptyText = null)
    {
        _recorder = recorder;
        InitializeComponent();
        if (faceStyle is not null)
        {
            Face.Style = SettingsUi.StyleOf(faceStyle);
        }
        if (emptyText is not null)
        {
            _emptyText = emptyText;
            _empty = new TextBlock { Style = SettingsUi.StyleOf("SettingsNote"), VerticalAlignment = VerticalAlignment.Center, Visibility = Visibility.Collapsed };
            FaceContent.Children.Add(_empty);
        }
        Face.Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0);
        Face.BorderThickness = new Thickness(SettingsLayout.Border);
        AutomationProperties.SetAutomationId(Face, automationId);
        AutomationProperties.SetName(Face, label);
        Prompt.Text = ShortcutRecorder.PromptText;
        if (isClearable)
        {
            _clear = ClearButton(label);
            // The face moves from the template's root into a row with the clear button before it.
            Content = null;
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = SettingsLayout.ControlGap };
            row.Children.Add(_clear);
            row.Children.Add(Face);
            Content = row;
            if (faceStyle is not null)
            {
                // A quiet face gets a quiet clear button of its own height beside it.
                _clear.Style = SettingsUi.StyleOf("SettingsGhostChipButton");
                row.Spacing = SettingsLayout.KeycapGap;
            }
        }
        Show(combo);
        Face.Click += (_, _) =>
        {
            if (_recorder.Recording)
            {
                Cancel();
            }
            else
            {
                StartRecording();
            }
        };
        Face.PreviewKeyDown += OnKey;
        // Print Screen reaches a window only as a key release, so that one key is also taken from the release.
        Face.PreviewKeyUp += (sender, e) =>
        {
            if (e.Key == VirtualKey.Snapshot)
            {
                OnKey(sender, e);
            }
        };
        Face.LostFocus += (_, _) => Cancel();
    }

    /// <summary>Starts recording as a click on it would, with the keyboard focus on it so the keys reach it.</summary>
    public void Begin()
    {
        _ = Face.Focus(FocusState.Programmatic);
        StartRecording();
    }

    /// <summary>The window closed, lost focus or changed page.</summary>
    public void Cancel()
    {
        if (_recorder.Recording)
        {
            _recorder.Cancel();
            ShowCaps();
        }
    }

    /// <summary>Whether this recorder is listening now.</summary>
    public bool IsRecording => _recorder.Recording && Prompt.Visibility == Visibility.Visible;

    /// <summary>Shows the call to record on an empty recorder, as its row's hover or focus asks.</summary>
    public void Reveal(bool on)
    {
        _revealed = on;
        if (_empty is { } empty)
        {
            empty.Text = on ? _emptyText : EmptyRest;
        }
    }

    // A quiet dash where an empty recorder sits at rest, so the column still reads as a column.
    private const string EmptyRest = "\u2014";

    /// <summary>Shows a combo as keycaps.</summary>
    public void Show(Combo? combo)
    {
        _combo = combo;
        Caps.Children.Clear();
        if (combo is null && _empty is not null)
        {
            Reveal(_revealed);
        }
        else
        {
            var parts = combo?.DisplayWithHyper(Pages.ErgonomicsSections.HyperKeycapMask).Split('+') ?? ["None"];
            Caps.Children.Add(SettingsUi.Keycaps(parts));
        }
        ShowCaps();
    }

    private Button ClearButton(string label)
    {
        var glyph = new SymbolIcon { Symbol = Symbol.Cancel, Style = SettingsUi.StyleOf("SettingsTileGlyph") };
        var button = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            Content = new Viewbox { Width = Flash.Design.FlashTokens.Font.Size.Keycap, Height = Flash.Design.FlashTokens.Font.Size.Keycap, Child = glyph },
            Padding = new Thickness(SettingsLayout.KeycapPadding, 0, SettingsLayout.KeycapPadding, 0),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        AutomationProperties.SetName(button, $"Clear {label}");
        AutomationProperties.SetAutomationId(button, "flash.settings.shortcut-clear");
        ToolTipService.SetToolTip(button, "Clear shortcut");
        button.Click += (_, _) =>
        {
            Cleared?.Invoke();
            Show(null);
        };
        return button;
    }

    private void StartRecording()
    {
        _recorder.Start();
        Caps.Visibility = Visibility.Collapsed;
        if (_empty is { } empty)
        {
            empty.Visibility = Visibility.Collapsed;
        }
        Prompt.Text = ShortcutRecorder.PromptText;
        Prompt.Visibility = Visibility.Visible;
        if (_clear is { } clear)
        {
            clear.Visibility = Visibility.Collapsed;
        }
    }

    private void ShowCaps()
    {
        Caps.Visibility = Visibility.Visible;
        Prompt.Visibility = Visibility.Collapsed;
        if (_empty is { } empty)
        {
            empty.Visibility = _combo is null ? Visibility.Visible : Visibility.Collapsed;
        }
        if (_clear is { } clear)
        {
            clear.Visibility = _combo is null ? Visibility.Collapsed : Visibility.Visible;
        }
    }

    private void OnKey(object sender, KeyRoutedEventArgs e)
    {
        if (!_recorder.Recording)
        {
            return;
        }
        // Every key is the recorder's while it listens: none may reach the page or open a system menu.
        e.Handled = true;
        static bool Down(VirtualKey key) => InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);
        var mods = HotKeyModifiers.None;
        if (Down(VirtualKey.Control))
        {
            mods |= HotKeyModifiers.Control;
        }
        if (Down(VirtualKey.Menu))
        {
            mods |= HotKeyModifiers.Alt;
        }
        if (Down(VirtualKey.Shift))
        {
            mods |= HotKeyModifiers.Shift;
        }
        if (Down(VirtualKey.LeftWindows) || Down(VirtualKey.RightWindows))
        {
            mods |= HotKeyModifiers.Win;
        }
        switch (_recorder.Key((uint)e.Key, e.KeyStatus.ScanCode, mods))
        {
            case RecorderStep.Taken when _recorder.Taken is { } combo:
                // The page checks and writes while every hotkey is still off, then they come back. A refused
                // combo leaves the one that was set showing, as it is still the one that works.
                var line = Taken?.Invoke(combo);
                _recorder.Finish(line is null);
                Show(line is null ? combo : _combo);
                break;
            case RecorderStep.Cleared:
                Cleared?.Invoke();
                _recorder.Finish(true);
                // A clearable shortcut is gone now; the launcher's falls back to its default, which the
                // page's next build shows.
                if (_clear is null)
                {
                    ShowCaps();
                }
                else
                {
                    Show(null);
                }
                break;
            case RecorderStep.Cancelled:
                ShowCaps();
                break;
            case RecorderStep.Refused:
                Prompt.Text = _recorder.Line ?? ShortcutRecorder.PromptText;
                break;
            default:
                break;
        }
    }
}
