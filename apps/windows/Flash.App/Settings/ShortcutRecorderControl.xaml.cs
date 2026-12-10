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
/// The recorder: a click starts listening (every Flash hotkey is off meanwhile), the next combo is taken
/// from the key events, Esc cancels, Backspace or Delete clears; losing focus cancels.
/// </summary>
internal sealed partial class ShortcutRecorderControl : UserControl
{
    private readonly ShortcutRecorder _recorder;

    /// <summary>A combo was taken; the page writes it and returns the line to show, or null.</summary>
    public Func<Combo, string?>? Taken { get; set; }

    /// <summary>Backspace or Delete: the page clears the shortcut.</summary>
    public Action? Cleared { get; set; }

    public ShortcutRecorderControl(ShortcutRecorder recorder, Combo? combo, string automationId, string label)
    {
        _recorder = recorder;
        InitializeComponent();
        Face.Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0);
        Face.BorderThickness = new Thickness(SettingsLayout.Border);
        AutomationProperties.SetAutomationId(Face, automationId);
        AutomationProperties.SetName(Face, label);
        Prompt.Text = ShortcutRecorder.PromptText;
        Show(combo);
        Face.Click += (_, _) =>
        {
            _recorder.Start();
            Caps.Visibility = Visibility.Collapsed;
            Prompt.Visibility = Visibility.Visible;
        };
        Face.PreviewKeyDown += OnKey;
        Face.LostFocus += (_, _) => Cancel();
    }

    /// <summary>Starts recording as a click on it would, with the keyboard focus on it so the keys reach it.</summary>
    public void Begin()
    {
        _ = Face.Focus(FocusState.Programmatic);
        _recorder.Start();
        Caps.Visibility = Visibility.Collapsed;
        Prompt.Visibility = Visibility.Visible;
    }

    /// <summary>The window closed, lost focus or changed page.</summary>
    public void Cancel()
    {
        if (_recorder.Recording)
        {
            _recorder.Cancel();
            Caps.Visibility = Visibility.Visible;
            Prompt.Visibility = Visibility.Collapsed;
        }
    }

    /// <summary>Shows a combo as keycaps.</summary>
    public void Show(Combo? combo)
    {
        Caps.Children.Clear();
        var parts = combo?.Display.Split('+') ?? ["None"];
        Caps.Children.Add(SettingsUi.Keycaps(parts));
        Caps.Visibility = Visibility.Visible;
        Prompt.Visibility = Visibility.Collapsed;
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
                // The page checks and writes while every hotkey is still off, then they come back.
                var line = Taken?.Invoke(combo);
                _recorder.Finish(line is null);
                Show(line is null ? combo : null);
                break;
            case RecorderStep.Cleared:
                Cleared?.Invoke();
                _recorder.Finish(true);
                break;
            case RecorderStep.Cancelled:
                Caps.Visibility = Visibility.Visible;
                Prompt.Visibility = Visibility.Collapsed;
                break;
            case RecorderStep.Refused:
                Prompt.Text = _recorder.Line ?? ShortcutRecorder.PromptText;
                break;
            default:
                break;
        }
    }
}
