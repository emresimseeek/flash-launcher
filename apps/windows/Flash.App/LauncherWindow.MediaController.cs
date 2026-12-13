using Flash.App.Launcher;
using Flash.Core;
using Flash.Design;
using Flash.Kit.NowPlaying;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

/// <summary>The Now Playing scope's Media Controller surface: where it is mounted and which keys it takes.</summary>
public sealed partial class LauncherWindow
{
    private FrameworkElement? _mediaRoot;
    private MediaControllerModel? _mediaModel;
    private Func<MediaKeyIntent, bool>? _mediaIntent;

    /// <summary>Connects the Media Controller: <paramref name="view"/> replaces the track rows while the Now
    /// Playing scope is open, <paramref name="model"/> names the player it shows, and <paramref name="intent"/>
    /// runs a key's intent, false when it did nothing.</summary>
    internal void AttachMediaController(MediaControllerSurfaceView view, MediaControllerModel model, Func<MediaKeyIntent, bool> intent)
    {
        _mediaRoot = view.Root;
        _mediaModel = model;
        _mediaIntent = intent;
        view.AttachContrast(_highContrast);
    }

    /// <summary>Makes the shown player and the selected row one selection again after either moved.</summary>
    internal void SyncMediaSelection() => _ = SyncMediaRow();

    // The row follows the shown player (a new block starts on its first row); with typed text that filtered
    // the player out, the player follows the row. True when the row moved, which draws the panel again.
    private bool SyncMediaRow()
    {
        if (!MediaControllerNow() || _mediaModel is not { } model || _session is not { Block: { } block } session || _itemKeyOf is not { } keyOf)
        {
            return false;
        }
        var step = MediaControllerModel.Reconcile(
            model.Selected?.Record.Token,
            session.Selection,
            block.Count,
            row => keyOf(block.QueryNo, block.BlockNo, (uint)row));
        if (step.Token is { } token)
        {
            _ = model.SelectToken(token);
        }
        if (step.Row < 0)
        {
            return false;
        }
        // Reconciling the same row is not a user pick, so it must not arm a search link's rows.
        if (step.Row != session.Selection)
        {
            session.Select(step.Row);
        }
        return true;
    }

    // A document a plugin pushed over the scope keeps the panel; the controller is the scope's own view.
    private bool MediaControllerNow() =>
        _mediaRoot is not null && _session is { Scope: SearchScope.NowPlaying } && _pluginPage is not { IsOpen: true };

    private bool RenderMediaController()
    {
        if (!MediaControllerNow() || _session is not { } session)
        {
            return false;
        }
        // Moving the row draws the panel again from the top, with the footer for the shown player.
        if (SyncMediaRow())
        {
            return true;
        }
        _richUiHost.Clear();
        PluginSurface.Child = _mediaRoot;
        PluginSurface.Height = FlashTokens.Launcher.MaxVisibleRows * FlashTokens.Launcher.RowHeight;
        ListArea.Visibility = Visibility.Collapsed;
        PluginSurface.Visibility = Visibility.Visible;
        DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
        ShowSearchHint();
        ShowFooterWords(session.SelectedActions());
        Reframe(ContentNow());
        return true;
    }

    // Enter, Left, Right and Tab drive the player while the field is empty; with text they stay the field's.
    // Ctrl+L, Ctrl+R, Ctrl+M (mute), Ctrl+O (show in player) and Ctrl+B (tray player) work with text too.
    // Up and Down step through the players and are always kept, so the hidden rows never move under the
    // controller. Shift and Alt keep the other keys where they were; a composition and the open actions
    // panel keep every key.
    private bool MediaKey(KeyRoutedEventArgs e, bool control)
    {
        if (_mediaIntent is not { } run
            || WebPanelNow()
            || !MediaControllerNow()
            || _session is not { Composing: false }
            || ActionsOpen?.Invoke() == true)
        {
            return false;
        }
        var name = e.Key switch
        {
            VirtualKey.Up => MediaKeyName.Up,
            VirtualKey.Down => MediaKeyName.Down,
            VirtualKey.Enter => MediaKeyName.Enter,
            VirtualKey.Left => MediaKeyName.Left,
            VirtualKey.Right => MediaKeyName.Right,
            VirtualKey.Tab => MediaKeyName.Tab,
            VirtualKey.L => MediaKeyName.L,
            VirtualKey.R => MediaKeyName.R,
            VirtualKey.M => MediaKeyName.M,
            VirtualKey.O => MediaKeyName.O,
            VirtualKey.B => MediaKeyName.B,
            _ => MediaKeyName.Other,
        };
        var holds = MediaControllerModel.Holds(name);
        if (!holds && (Down(VirtualKey.Shift) || Down(VirtualKey.Menu)))
        {
            return false;
        }
        var intent = MediaControllerModel.IntentOf(name, control, Query.Text.Length == 0);
        if (intent == MediaKeyIntent.None || (!run(intent) && !holds))
        {
            return false;
        }
        e.Handled = true;
        _timing.Line($"key name=media intent={intent}");
        return true;
    }
}
