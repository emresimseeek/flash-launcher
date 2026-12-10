namespace Flash.Kit.Display;

/// <summary>Built-in city specification for offline NOAA sunrise and sunset calculations.</summary>
/// <param name="Id">Stable lowercase city identifier.</param>
/// <param name="Name">Human-readable city name.</param>
/// <param name="Latitude">Latitude in decimal degrees (north positive).</param>
/// <param name="Longitude">Longitude in decimal degrees (east positive).</param>
/// <param name="IanaTimeZone">IANA timezone identifier.</param>
/// <param name="WindowsTimeZone">Windows timezone identifier fallback.</param>
public sealed record SolarCity(
    string Id,
    string Name,
    double Latitude,
    double Longitude,
    string IanaTimeZone,
    string WindowsTimeZone);

/// <summary>Computed local sunrise and sunset instants for a calendar date.</summary>
/// <param name="Sunrise">Local sunrise timestamp.</param>
/// <param name="Sunset">Local sunset timestamp.</param>
public readonly record struct SunTimes(DateTimeOffset Sunrise, DateTimeOffset Sunset);

/// <summary>
/// Pure offline NOAA solar position calculator (zero network, zero location permission).
/// Provides sunrise and sunset times for 8 built-in global cities matching macOS Auto Theme.
/// </summary>
public static class SolarCalculator
{
    /// <summary>Official NOAA sunrise/sunset zenith angle in degrees (atmospheric refraction included).</summary>
    private const double ZenithDegrees = 90.833;

    /// <summary>Eight built-in cities (parity with macOS Auto Theme).</summary>
    public static IReadOnlyList<SolarCity> Cities { get; } =
    [
        new("istanbul", "Istanbul", 41.0082, 28.9784, "Europe/Istanbul", "Turkey Standard Time"),
        new("london", "London", 51.5074, -0.1278, "Europe/London", "GMT Standard Time"),
        new("new_york", "New York", 40.7128, -74.0060, "America/New_York", "Eastern Standard Time"),
        new("san_francisco", "San Francisco", 37.7749, -122.4194, "America/Los_Angeles", "Pacific Standard Time"),
        new("berlin", "Berlin", 52.5200, 13.4050, "Europe/Berlin", "W. Europe Standard Time"),
        new("tokyo", "Tokyo", 35.6762, 139.6503, "Asia/Tokyo", "Tokyo Standard Time"),
        new("sydney", "Sydney", -33.8688, 151.2093, "Australia/Sydney", "AUS Eastern Standard Time"),
        new("singapore", "Singapore", 1.3521, 103.8198, "Asia/Singapore", "Singapore Standard Time"),
    ];

    /// <summary>Finds a built-in city by ID, defaulting to Istanbul.</summary>
    public static SolarCity FindCity(string? id)
    {
        if (!string.IsNullOrWhiteSpace(id))
        {
            foreach (var city in Cities)
            {
                if (string.Equals(city.Id, id, StringComparison.OrdinalIgnoreCase))
                {
                    return city;
                }
            }
        }
        return Cities[0];
    }

    /// <summary>Resolves the <see cref="TimeZoneInfo"/> for <paramref name="city"/>.</summary>
    public static TimeZoneInfo ResolveTimeZone(SolarCity city) =>
        WorldClockModel.ResolveTimeZone(city.IanaTimeZone, city.WindowsTimeZone);

    /// <summary>
    /// Computes local sunrise and sunset for <paramref name="localDate"/> using the NOAA
    /// fractional-year solar declination and equation-of-time algorithm.
    /// </summary>
    public static SunTimes ComputeSunTimes(
        DateOnly localDate,
        double latitudeDeg,
        double longitudeDeg,
        TimeZoneInfo timeZone)
    {
        var dayOfYear = localDate.DayOfYear;
        var daysInYear = DateTime.IsLeapYear(localDate.Year) ? 366.0 : 365.0;
        var gamma = (2.0 * Math.PI / daysInYear) * (dayOfYear - 1);

        // Equation of time in minutes.
        var eqTime = 229.18 * (
            0.000075
            + (0.001868 * Math.Cos(gamma))
            - (0.032077 * Math.Sin(gamma))
            - (0.014615 * Math.Cos(2.0 * gamma))
            - (0.040849 * Math.Sin(2.0 * gamma)));

        // Solar declination angle in radians.
        var decl = 0.006918
            - (0.399912 * Math.Cos(gamma))
            + (0.070257 * Math.Sin(gamma))
            - (0.006758 * Math.Cos(2.0 * gamma))
            + (0.000907 * Math.Sin(2.0 * gamma))
            - (0.002697 * Math.Cos(3.0 * gamma))
            + (0.00148 * Math.Sin(3.0 * gamma));

        var latRad = DegToRad(latitudeDeg);
        var zenithRad = DegToRad(ZenithDegrees);
        var cosHa = (Math.Cos(zenithRad) / (Math.Cos(latRad) * Math.Cos(decl)))
            - (Math.Tan(latRad) * Math.Tan(decl));

        double sunriseUtcMin;
        double sunsetUtcMin;
        if (cosHa < -1.0 || cosHa > 1.0)
        {
            // Polar day/night fallback: 06:00 and 18:00 local.
            var noonLocal = new DateTime(localDate.Year, localDate.Month, localDate.Day, 12, 0, 0, DateTimeKind.Unspecified);
            var offset = timeZone.GetUtcOffset(noonLocal);
            return new SunTimes(
                new DateTimeOffset(localDate.Year, localDate.Month, localDate.Day, 6, 0, 0, offset),
                new DateTimeOffset(localDate.Year, localDate.Month, localDate.Day, 18, 0, 0, offset));
        }

        var haDeg = RadToDeg(Math.Acos(cosHa));
        sunriseUtcMin = 720.0 - (4.0 * (longitudeDeg + haDeg)) - eqTime;
        sunsetUtcMin = 720.0 - (4.0 * (longitudeDeg - haDeg)) - eqTime;

        var utcMidnight = new DateTimeOffset(localDate.Year, localDate.Month, localDate.Day, 0, 0, 0, TimeSpan.Zero);
        var sunrise = TimeZoneInfo.ConvertTime(utcMidnight.AddMinutes(sunriseUtcMin), timeZone);
        var sunset = TimeZoneInfo.ConvertTime(utcMidnight.AddMinutes(sunsetUtcMin), timeZone);
        return new SunTimes(sunrise, sunset);
    }

    private static double DegToRad(double deg) => deg * (Math.PI / 180.0);

    private static double RadToDeg(double rad) => rad * (180.0 / Math.PI);
}
