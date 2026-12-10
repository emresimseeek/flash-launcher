namespace Flash.Kit.HotKey;

/// <summary>Registers one system-wide hotkey for the owner window. Called on that window's thread only:
/// RegisterHotKey fails for a window another thread created.</summary>
public interface IHotkeyRegistrar
{
    /// <summary>Registers the hotkey; returns 0 or the Win32 error read right after the call.</summary>
    int Register(HotKeyModifiers flags, uint virtualKey);

    /// <summary>Releases the hotkey if it is held; never fails loudly.</summary>
    void Unregister();
}

/// <summary>What the last registration attempt gave.</summary>
public enum HotKeyOutcome
{
    /// <summary>Nothing attempted yet.</summary>
    None,
    /// <summary>The combo is held.</summary>
    Registered,
    /// <summary>Another app holds the combo (ERROR_HOTKEY_ALREADY_REGISTERED).</summary>
    Taken,
    /// <summary>Any other Win32 error.</summary>
    Failed,
    /// <summary>The key has no Windows virtual key.</summary>
    Unsupported,
    /// <summary>The setting is not a combo.</summary>
    Invalid,
    /// <summary>Flash or Windows keeps the combo for itself.</summary>
    Refused,
}

/// <summary>
/// The launcher hotkey's state: the combo the setting wants, the one held now, and the last result.
/// No other combo is ever chosen in the user's name and none is shared; a change that fails (taken,
/// or not a combo) keeps the combo that worked before, so a typo never leaves Flash without a shortcut.
/// </summary>
public sealed class HotKeyCenter(IHotkeyRegistrar registrar, IKeyboardLayout layout, Func<Combo, string?>? refuse = null)
{
    private bool _paused;
    private Combo? _heldBeforePause;
    private string? _refusal;

    /// <summary>ERROR_HOTKEY_ALREADY_REGISTERED.</summary>
    public const int ErrorHotkeyAlreadyRegistered = 1409;

    /// <summary>The combo the setting asks for, when it parses.</summary>
    public Combo? Wanted { get; private set; }

    /// <summary>The combo held now, or null.</summary>
    public Combo? Registered { get; private set; }

    /// <summary>The last attempt's result.</summary>
    public HotKeyOutcome Outcome { get; private set; }

    /// <summary>The Win32 error of the last attempt, 0 when none.</summary>
    public int Error { get; private set; }

    /// <summary>Applies a setting fragment ("alt+Space") and returns the new outcome. The same wanted combo
    /// that is already held is left alone.</summary>
    public HotKeyOutcome Apply(string settingFragment)
    {
        var (combo, _) = Combo.FromSettingFragment(settingFragment);
        if (combo is null)
        {
            Wanted = null;
            return Set(HotKeyOutcome.Invalid, 0);
        }
        return Apply(combo);
    }

    /// <summary>Registers <paramref name="combo"/>, releasing the held one first: the same window and id
    /// registered twice would keep both.</summary>
    public HotKeyOutcome Apply(Combo combo)
    {
        if (_paused)
        {
            // While the recorder listens nothing is registered; the newest wish is applied on resume.
            Wanted = combo;
            return Outcome;
        }
        if (combo == Registered && Outcome == HotKeyOutcome.Registered)
        {
            Wanted = combo;
            return Outcome;
        }
        var previous = Registered;
        Wanted = combo;
        Release();
        var outcome = TryRegister(combo);
        if (outcome != HotKeyOutcome.Registered && previous is not null)
        {
            var error = Error;
            if (TryRegister(previous) == HotKeyOutcome.Registered)
            {
                // The new combo's failure stays the visible result; the old one keeps working.
                Outcome = outcome;
                Error = error;
            }
        }
        return Outcome;
    }

    /// <summary>Unregisters the combo while the recorder listens, so a pressed combo arrives as a key.</summary>
    public void Pause()
    {
        if (_paused)
        {
            return;
        }
        _paused = true;
        _heldBeforePause = Registered;
        Release();
    }

    /// <summary>Registers again what is wanted now, once, keeping the combo held before the pause when the
    /// wanted one fails; returns the outcome.</summary>
    public HotKeyOutcome Resume()
    {
        if (!_paused)
        {
            return Outcome;
        }
        _paused = false;
        var previous = _heldBeforePause;
        _heldBeforePause = null;
        if (Wanted is not { } wanted)
        {
            // A hand edit made the setting invalid during the pause: the combo held before keeps working.
            if (previous is not null)
            {
                var invalid = Outcome;
                var invalidError = Error;
                if (TryRegister(previous) == HotKeyOutcome.Registered)
                {
                    Outcome = invalid;
                    Error = invalidError;
                }
            }
            return Outcome;
        }
        var outcome = TryRegister(wanted);
        if (outcome != HotKeyOutcome.Registered && previous is not null && previous != wanted)
        {
            var error = Error;
            if (TryRegister(previous) == HotKeyOutcome.Registered)
            {
                Outcome = outcome;
                Error = error;
            }
        }
        return Outcome;
    }

    /// <summary>Whether the recorder holds every hotkey off.</summary>
    public bool Paused => _paused;

    /// <summary>Releases the hotkey (quit).</summary>
    public void Release()
    {
        if (Registered is not null)
        {
            registrar.Unregister();
            Registered = null;
        }
    }

    /// <summary>The line the tray and the panel show for a failure, or null when the hotkey works.</summary>
    public string? StatusText => Outcome switch
    {
        HotKeyOutcome.Taken => $"{Wanted?.Display} is used by another app. Choose another shortcut.",
        HotKeyOutcome.Failed => $"{Wanted?.Display} could not be registered (error {Error})",
        HotKeyOutcome.Unsupported => $"{Wanted?.Display} is not supported on Windows",
        HotKeyOutcome.Invalid => "Your saved launcher shortcut is not valid",
        HotKeyOutcome.Refused => _refusal,
        _ => null,
    };

    private HotKeyOutcome TryRegister(Combo combo)
    {
        if (refuse?.Invoke(combo) is { } refusal)
        {
            _refusal = refusal;
            return Set(HotKeyOutcome.Refused, 0);
        }
        if (KeyCodes.Resolve(combo.Code, layout) is not { } vk)
        {
            return Set(HotKeyOutcome.Unsupported, 0);
        }
        var error = registrar.Register(combo.RegisterFlags, vk);
        if (error == 0)
        {
            Registered = combo;
            return Set(HotKeyOutcome.Registered, 0);
        }
        return Set(error == ErrorHotkeyAlreadyRegistered ? HotKeyOutcome.Taken : HotKeyOutcome.Failed, error);
    }

    private HotKeyOutcome Set(HotKeyOutcome outcome, int error)
    {
        Outcome = outcome;
        Error = error;
        return outcome;
    }
}
