using Flash.App.Platform;
using Flash.Kit.Actions;
using Flash.Kit.GameMode;
using Flash.Kit.HotKey;
using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>The Game Mode Guard: Flash's global hotkeys step aside while a fullscreen game is in front.</summary>
public partial class App
{
    private const string GameModeFile = "game-mode-guard.json";

    private GameModeGuard? _gameMode;
    private HotkeyPauseGate? _hotkeyGate;

    /// <summary>The one place the hotkeys are paused from: the shortcut recorder and the guard each hold a reason.</summary>
    private HotkeyPauseGate HotkeyGate => _hotkeyGate ??= new HotkeyPauseGate(PauseAllHotkeys, ResumeAllHotkeys);

    /// <summary>Whether a fullscreen game holds the foreground; a surface that hides during games watches
    /// <see cref="GameModeGuard.ActiveChanged"/> on <see cref="GameMode"/>.</summary>
    internal bool IsGameModeActive => _gameMode?.IsGameModeActive == true;

    /// <summary>The guard, for surfaces that subscribe to its state; null before start or after quit.</summary>
    internal GameModeGuard? GameMode => _gameMode;

    private void StartGameModeGuard()
    {
        IGameModeStore store = Program.Switches.MemoryStores
            ? new InMemoryGameModeStore()
            : new FileGameModeStore(Path.Combine(_paths.Data, GameModeFile));
        _gameMode = new GameModeGuard(new Win32GameModeDetector(), store);
        _gameMode.ActiveChanged += OnGameModeChanged;
        _gameMode.Start();
        AppLog.Info(_gameMode.LogLine());
    }

    private void OnGameModeChanged(bool active)
    {
        if (_quitting)
        {
            return;
        }
        if (active)
        {
            // The launcher must not stay over the game, and its keys go back to the game.
            _controller?.Hide(HideReason.Deactivated);
        }
        HotkeyGate.Set(HotkeyPauseGate.GameMode, active);
        AppLog.Info(_gameMode?.LogLine() ?? "game_mode disposed");
    }

    private void ToggleGameModeGuard()
    {
        if (_gameMode is not { } guard)
        {
            ((IActionHost)this).SetActionStatus("Game Mode Guard is not available");
            return;
        }
        var line = guard.Toggle();
        AppLog.Info(guard.LogLine());
        ((IActionHost)this).SetActionStatus(line);
    }

    private void DisposeGameModeGuard()
    {
        if (_gameMode is not { } guard)
        {
            return;
        }
        guard.ActiveChanged -= OnGameModeChanged;
        guard.Dispose();
        _gameMode = null;
        if (!_quitting)
        {
            _hotkeyGate?.Release(HotkeyPauseGate.GameMode);
        }
    }
}
