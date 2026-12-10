namespace Flash.Kit.Settings;

/// <summary>The login task's state, with the numbers of the system's own state enum.</summary>
public enum LoginState
{
    /// <summary>Off.</summary>
    Disabled = 0,
    /// <summary>Turned off by the user in Windows; Flash cannot turn it on again.</summary>
    DisabledByUser = 1,
    /// <summary>On.</summary>
    Enabled = 2,
    /// <summary>Turned off by policy, or not supported here.</summary>
    DisabledByPolicy = 3,
    /// <summary>Turned on by policy.</summary>
    EnabledByPolicy = 4,
    /// <summary>The task could not be read.</summary>
    Unavailable = -1,
}

/// <summary>"Open Flash at login": the app's login task.</summary>
public interface ILoginItem
{
    /// <summary>The state now; the user can change it outside Flash at any time.</summary>
    Task<LoginState> StateAsync();

    /// <summary>Asks to turn it on; returns the state after.</summary>
    Task<LoginState> EnableAsync();

    /// <summary>Turns it off; returns the state after.</summary>
    Task<LoginState> DisableAsync();
}

/// <summary>The login item of every test launch: it records the calls and never touches the system.</summary>
public sealed class FakeLoginItem(LoginState initial = LoginState.Disabled) : ILoginItem
{
    /// <summary>The calls in order.</summary>
    public List<string> Calls { get; } = [];

    /// <summary>The state the fake holds.</summary>
    public LoginState State { get; set; } = initial;

    /// <summary>Told after each enable or disable, so a real-app run can see the switch reach the fake.</summary>
    public Action<FakeLoginItem>? Changed { get; set; }

    /// <summary>The enable calls so far.</summary>
    public int Enables => Calls.Count(c => c == "enable");

    /// <summary>The disable calls so far.</summary>
    public int Disables => Calls.Count(c => c == "disable");

    /// <inheritdoc />
    public Task<LoginState> StateAsync()
    {
        Calls.Add("state");
        return Task.FromResult(State);
    }

    /// <inheritdoc />
    public Task<LoginState> EnableAsync()
    {
        Calls.Add("enable");
        if (State == LoginState.Disabled)
        {
            State = LoginState.Enabled;
        }
        Changed?.Invoke(this);
        return Task.FromResult(State);
    }

    /// <inheritdoc />
    public Task<LoginState> DisableAsync()
    {
        Calls.Add("disable");
        if (State == LoginState.Enabled)
        {
            State = LoginState.Disabled;
        }
        Changed?.Invoke(this);
        return Task.FromResult(State);
    }
}

/// <summary>How the switch shows a state: on, whether it can be toggled, and the line under it.</summary>
public sealed record LoginSwitch(bool IsOn, bool CanToggle, string? Note)
{
    /// <summary>The "Turned off in Windows Settings" line.</summary>
    public const string UserOffText = "Turned off in Windows Settings > Apps > Startup";
    /// <summary>The policy line.</summary>
    public const string PolicyOffText = "Turned off by your organization or not supported on this PC";
    /// <summary>The line when the task cannot be read.</summary>
    public const string UnavailableText = "Open at login is not available for this copy of Flash";

    /// <summary>The switch for <paramref name="state"/>.</summary>
    public static LoginSwitch For(LoginState state) => state switch
    {
        LoginState.Enabled => new(true, true, null),
        LoginState.Disabled => new(false, true, null),
        LoginState.DisabledByUser => new(false, false, UserOffText),
        LoginState.DisabledByPolicy => new(false, false, PolicyOffText),
        LoginState.EnabledByPolicy => new(true, false, null),
        _ => new(false, false, UnavailableText),
    };
}

/// <summary>The switch's logic: the state is read again on each window activation and before each toggle,
/// and a toggle asks only for the change the user made. Flash never turns it on by itself.</summary>
public sealed class LoginToggle(ILoginItem item)
{
    /// <summary>The state last read.</summary>
    public LoginState State { get; private set; } = LoginState.Unavailable;

    /// <summary>The switch for the state last read.</summary>
    public LoginSwitch Switch => LoginSwitch.For(State);

    /// <summary>Reads the state (window activation).</summary>
    public async Task RefreshAsync() => State = await item.StateAsync().ConfigureAwait(true);

    /// <summary>The user flipped the switch to <paramref name="on"/>.</summary>
    public async Task ToggleAsync(bool on)
    {
        State = await item.StateAsync().ConfigureAwait(true);
        if (!LoginSwitch.For(State).CanToggle || LoginSwitch.For(State).IsOn == on)
        {
            return;
        }
        State = on ? await item.EnableAsync().ConfigureAwait(true) : await item.DisableAsync().ConfigureAwait(true);
    }
}
