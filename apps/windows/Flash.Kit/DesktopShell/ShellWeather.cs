using System.Globalization;
using System.Text.Json;

namespace Flash.Kit.DesktopShell;

/// <summary>One upcoming hourly forecast slot for the Weather widget's compact hourly strip.</summary>
/// <param name="Hour">Short 24-hour clock label (e.g. "16:00").</param>
/// <param name="TempC">Forecast temperature in degrees Celsius.</param>
/// <param name="Condition">Short sky word ("Clear", "Rain", ...).</param>
public sealed record ShellWeatherHour(string Hour, double TempC, string Condition);

/// <summary>The weather the top bar's chip shows. The city is the one the user typed, as the service names it.</summary>
/// <param name="TempC">The temperature now, in degrees Celsius.</param>
/// <param name="Condition">A short sky word ("Clear", "Rain", ...).</param>
/// <param name="City">The place.</param>
/// <param name="HighC">Today's high, when known.</param>
/// <param name="LowC">Today's low, when known.</param>
/// <param name="Hourly">Optional upcoming hourly forecast slots, when returned by the forecast service.</param>
public sealed record ShellWeather(
    double TempC,
    string Condition,
    string City,
    double? HighC,
    double? LowC,
    IReadOnlyList<ShellWeatherHour>? Hourly = null);

/// <summary>
/// Reads the weather for the bar's chip from a free, keyless forecast service: the typed city is looked up once
/// (its coordinates are kept), then the current temperature, sky and today's range are read. Only the city name
/// and the coordinates leave the machine, and only while the weather chip is on.
/// </summary>
public static class ShellWeatherReader
{
    /// <summary>How long a reading stays fresh.</summary>
    public static readonly TimeSpan Fresh = TimeSpan.FromMinutes(15);

    /// <summary>The place lookup for <paramref name="city"/>.</summary>
    public static Uri GeocodeUri(string city)
    {
        ArgumentNullException.ThrowIfNull(city);
        return new Uri("https://geocoding-api.open-meteo.com/v1/search?count=1&language=en&format=json&name="
            + Uri.EscapeDataString(city.Trim()));
    }

    /// <summary>The forecast read for a place.</summary>
    public static Uri ForecastUri(double latitude, double longitude) => new(string.Create(CultureInfo.InvariantCulture,
        $"https://api.open-meteo.com/v1/forecast?latitude={latitude:0.####}&longitude={longitude:0.####}&current=temperature_2m,weather_code&hourly=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1&forecast_hours=4"));

    /// <summary>The first place of a lookup answer, or null when none matched.</summary>
    public static (double Latitude, double Longitude, string Name)? ParsePlace(string json)
    {
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("results", out var results) || results.ValueKind != JsonValueKind.Array
                || results.GetArrayLength() == 0)
            {
                return null;
            }
            var first = results[0];
            if (!first.TryGetProperty("latitude", out var lat) || !lat.TryGetDouble(out var la)
                || !first.TryGetProperty("longitude", out var lon) || !lon.TryGetDouble(out var lo))
            {
                return null;
            }
            var name = first.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String ? n.GetString() : null;
            return (la, lo, string.IsNullOrWhiteSpace(name) ? "" : name!);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>The reading in a forecast answer for <paramref name="city"/>, or null when it holds none.</summary>
    public static ShellWeather? ParseForecast(string json, string city)
    {
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("current", out var current)
                || !current.TryGetProperty("temperature_2m", out var t) || !t.TryGetDouble(out var temp))
            {
                return null;
            }
            var code = current.TryGetProperty("weather_code", out var c) && c.TryGetInt32(out var wc) ? wc : -1;
            double? high = null, low = null;
            if (doc.RootElement.TryGetProperty("daily", out var daily))
            {
                high = First(daily, "temperature_2m_max");
                low = First(daily, "temperature_2m_min");
            }
            var hourly = doc.RootElement.TryGetProperty("hourly", out var hourlyEl) ? ParseHourly(hourlyEl) : null;
            return new ShellWeather(temp, Condition(code), city, high, low, hourly);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>The sky word for a WMO weather code.</summary>
    public static string Condition(int code) => code switch
    {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 or 48 => "Fog",
        51 or 53 or 55 or 56 or 57 => "Drizzle",
        61 or 63 or 65 or 66 or 67 => "Rain",
        71 or 73 or 75 or 77 => "Snow",
        80 or 81 or 82 => "Showers",
        85 or 86 => "Snow showers",
        95 or 96 or 99 => "Thunderstorm",
        _ => "",
    };

    private static double? First(JsonElement parent, string name) =>
        parent.TryGetProperty(name, out var a) && a.ValueKind == JsonValueKind.Array && a.GetArrayLength() > 0
            && a[0].TryGetDouble(out var v) ? v : null;

    private static List<ShellWeatherHour>? ParseHourly(JsonElement hourly)
    {
        if (!hourly.TryGetProperty("time", out var times) || times.ValueKind != JsonValueKind.Array
            || !hourly.TryGetProperty("temperature_2m", out var temps) || temps.ValueKind != JsonValueKind.Array)
        {
            return null;
        }
        var hasCodes = hourly.TryGetProperty("weather_code", out var codes) && codes.ValueKind == JsonValueKind.Array;
        var count = Math.Min(4, Math.Min(times.GetArrayLength(), temps.GetArrayLength()));
        if (count == 0)
        {
            return null;
        }
        var slots = new List<ShellWeatherHour>(count);
        for (var i = 0; i < count; i++)
        {
            var rawTime = times[i].ValueKind == JsonValueKind.String ? times[i].GetString() : null;
            if (string.IsNullOrWhiteSpace(rawTime) || !temps[i].TryGetDouble(out var temp))
            {
                continue;
            }
            var tIndex = rawTime.IndexOf('T', StringComparison.Ordinal);
            var hour = tIndex >= 0 && tIndex + 1 < rawTime.Length ? rawTime[(tIndex + 1)..] : rawTime;
            var code = hasCodes && i < codes.GetArrayLength() && codes[i].TryGetInt32(out var wc) ? wc : -1;
            slots.Add(new ShellWeatherHour(hour, temp, Condition(code)));
        }
        return slots.Count > 0 ? slots : null;
    }
}
