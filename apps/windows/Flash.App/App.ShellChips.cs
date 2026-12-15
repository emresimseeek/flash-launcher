using System.Globalization;
using Flash.Kit.DesktopShell;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// What the shell helper's top bar chips ask of Flash: Flash AI, the quick timer (start, add a minute, open the
/// timer pill) and the weather reading. The weather is read only while its chip is on and a city is set; only the
/// city and its coordinates leave the machine, and neither is logged.
/// </summary>
public partial class App
{
    private static readonly TimeSpan _weatherTimeout = TimeSpan.FromSeconds(8);
    private HttpClient? _weatherHttp;
    private ShellWeather? _shellWeather;
    private string? _shellWeatherCity;
    private (double Latitude, double Longitude, string Name)? _shellWeatherPlace;
    private DateTimeOffset _shellWeatherRead;
    private bool _shellWeatherBusy;

    // Returns whether the action was one of the chips'.
    private bool OnShellChipAction(string? code, string? payload)
    {
        switch (code)
        {
            case "open_ai":
                OpenAiFromShell();
                return true;
            case "timer_start":
                var minutes = PayloadInt(payload, "minutes") ?? 5;
                StartShellTimer(Math.Clamp(minutes, 1, 480));
                return true;
            case "timer_add":
                _floatingTimer?.Extend(60 * Math.Clamp(PayloadInt(payload, "minutes") ?? 1, 1, 60));
                return true;
            case "open_timer":
                EnsureFloatingTimer().ShowHud();
                return true;
            case "weather_refresh":
                _ = RefreshShellWeatherAsync(force: true);
                return true;
            case "open_task_manager":
                OpenTaskManager();
                return true;
            default:
                return false;
        }
    }

    // Flash AI on: its chat window comes forward. Off: Settings opens at the AI page, where it is turned on.
    private void OpenAiFromShell()
    {
        if (_ai is null)
        {
            return;
        }
        if (!_ai.Current.Enabled)
        {
            OpenSettingsWindow(new SettingsTarget(AiPageId, "", SettingsFocus.Plugin));
            return;
        }
        ShowAiChat(null);
    }

    // Through the shell, as the Run box starts it: Task Manager asks for the highest rights the user has.
    private static void OpenTaskManager()
    {
        try
        {
            using var process = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("taskmgr.exe") { UseShellExecute = true });
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            AppLog.Info($"task manager not started type={e.GetType().Name}");
        }
    }

    private Display.FloatingTimerController EnsureFloatingTimer()
    {
        if (_floatingTimer is null)
        {
            _floatingTimer = new Display.FloatingTimerController(
                Appearance,
                line => ((Flash.Kit.Actions.IActionHost)this).SetActionStatus(line));
            _floatingTimer.Changed += OnShellTimerChanged;
        }
        return _floatingTimer;
    }

    private void StartShellTimer(int minutes)
    {
        var timer = EnsureFloatingTimer();
        timer.StartPreset(minutes * 60, string.Create(CultureInfo.InvariantCulture, $"Timer {minutes}m"));
        // The bar and the island show the countdown as soon as the snapshot reaches the helper.
        OnShellTimerChanged();
    }

    // Part of SyncDesktopShell: a stale or missing reading is fetched while the chip shows.
    private void SyncShellWeather(DesktopShellSettings settings)
    {
        if (!settings.TopBarEnabled || !settings.ShowWeatherChip || settings.WeatherCity.Length == 0)
        {
            if (_shellWeather is not null || _shellWeatherCity is not null)
            {
                _shellWeather = null;
                _shellWeatherCity = null;
                _shellWeatherPlace = null;
            }
            return;
        }
        if (_shellWeatherCity != settings.WeatherCity || DateTimeOffset.UtcNow - _shellWeatherRead > ShellWeatherReader.Fresh)
        {
            _ = RefreshShellWeatherAsync(force: false);
        }
    }

    private async Task RefreshShellWeatherAsync(bool force)
    {
        if (_quitting || _shellWeatherBusy || _desktopShell is not { } shell)
        {
            return;
        }
        var city = shell.Settings.WeatherCity;
        if (city.Length == 0 || !shell.Settings.ShowWeatherChip)
        {
            return;
        }
        if (!force && _shellWeatherCity == city && DateTimeOffset.UtcNow - _shellWeatherRead <= ShellWeatherReader.Fresh)
        {
            return;
        }
        _shellWeatherBusy = true;
        _shellWeatherRead = DateTimeOffset.UtcNow;
        try
        {
            _weatherHttp ??= new HttpClient { Timeout = _weatherTimeout };
            if (_shellWeatherCity != city || _shellWeatherPlace is null)
            {
                _shellWeatherPlace = ShellWeatherReader.ParsePlace(await _weatherHttp.GetStringAsync(ShellWeatherReader.GeocodeUri(city)));
                _shellWeatherCity = city;
            }
            if (_shellWeatherPlace is not { } place)
            {
                AppLog.Info("shell weather city not found");
                _shellWeather = null;
            }
            else
            {
                var name = place.Name.Length > 0 ? place.Name : city;
                _shellWeather = ShellWeatherReader.ParseForecast(
                    await _weatherHttp.GetStringAsync(ShellWeatherReader.ForecastUri(place.Latitude, place.Longitude)), name);
            }
        }
        catch (Exception e) when (e is HttpRequestException or TaskCanceledException or InvalidOperationException)
        {
            AppLog.Info($"shell weather not read type={e.GetType().Name}");
        }
        finally
        {
            _shellWeatherBusy = false;
        }
        SendShellActivity();
    }

    private static int? PayloadInt(string? payload, string name)
    {
        if (payload is null)
        {
            return null;
        }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(payload);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                && doc.RootElement.TryGetProperty(name, out var v) && v.TryGetInt32(out var n)
                ? n
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }
}
