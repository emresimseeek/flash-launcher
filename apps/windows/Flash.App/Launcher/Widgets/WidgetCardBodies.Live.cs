using System.Globalization;
using Flash.Design;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;

namespace Flash.App.Launcher.Widgets;

/// <summary>Weather, System Monitor and World Clock: the cards fed by live readings on this PC.</summary>
internal static partial class WidgetCardBodies
{
    private static WidgetCardBody Weather(WidgetCard card, WidgetRenderContext ctx)
    {
        var p = card.Payload;
        var configured = WidgetPayload.Bool(p, "configured");
        var unit = WidgetPayload.Str(p, "unit", "c");
        var city = WidgetPayload.Str(p, "city");
        var hero = WidgetLook.Hero("–");
        var condition = WidgetLook.Title(configured ? city : "Weather");
        var range = WidgetLook.Subtitle(configured ? "Reading…" : "Set a city to show the forecast");
        var texts = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        texts.Children.Add(condition);
        texts.Children.Add(range);
        var left = WidgetLook.Row(hero, texts);
        left.Spacing = FlashTokens.Space.S;
        hero.Visibility = configured ? Visibility.Visible : Visibility.Collapsed;

        var width = WidgetLook.WidthOf(card);
        var maxHourly = width switch
        {
            WidgetWidth.Wide => 4,
            WidgetWidth.Medium => 3,
            _ => 0,
        };
        Grid? hourlyGrid = null;
        UIElement? right = null;
        if (!configured && WidgetLook.ActionOf(card, "open_widget_config") is { } setup)
        {
            right = WidgetLook.Inline(card, setup, ctx);
        }
        else if (configured && maxHourly > 0)
        {
            hourlyGrid = new Grid
            {
                ColumnSpacing = FlashTokens.Space.S,
                VerticalAlignment = VerticalAlignment.Center,
                Visibility = Visibility.Collapsed,
            };
            right = hourlyGrid;
        }

        string Live()
        {
            if (ctx.Live?.Weather is not { } w || !string.Equals(ctx.Live.WeatherCity, city, StringComparison.Ordinal))
            {
                if (hourlyGrid is not null)
                {
                    hourlyGrid.Visibility = Visibility.Collapsed;
                }
                return configured ? "" : card.Badge;
            }
            hero.Text = Temperature(w.TempC, unit);
            condition.Text = w.Condition.Length > 0 ? w.Condition : w.City;
            range.Text = w.HighC is { } hi && w.LowC is { } lo
                ? $"{w.City}  ·  H {Temperature(hi, unit)}  L {Temperature(lo, unit)}"
                : w.City;
            if (hourlyGrid is not null)
            {
                UpdateHourlyStrip(hourlyGrid, w.Hourly, maxHourly, unit);
            }
            return "Now";
        }

        return new WidgetCardBody(WidgetLook.Split(left, right), Live);
    }

    private static void UpdateHourlyStrip(Grid grid, IReadOnlyList<Flash.Kit.DesktopShell.ShellWeatherHour>? hourly, int maxSlots, string unit)
    {
        if (hourly is not { Count: > 0 } || maxSlots <= 0)
        {
            grid.Visibility = Visibility.Collapsed;
            return;
        }
        grid.Children.Clear();
        grid.ColumnDefinitions.Clear();
        var column = 0;
        foreach (var slot in hourly.Take(maxSlots))
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var time = WidgetLook.Line(slot.Hour, FlashTokens.Widgets.MicroFontSize, "FlashTextTertiaryBrush");
            time.HorizontalAlignment = HorizontalAlignment.Center;
            var temp = WidgetLook.Line(Temperature(slot.TempC, unit), FlashTokens.Widgets.MicroFontSize, "FlashTextPrimaryBrush", strong: true);
            temp.HorizontalAlignment = HorizontalAlignment.Center;
            var stack = new StackPanel { VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
            stack.Children.Add(time);
            stack.Children.Add(temp);
            Grid.SetColumn(stack, column++);
            grid.Children.Add(stack);
        }
        grid.Visibility = column > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private static string Temperature(double celsius, string unit)
    {
        var value = unit == "f" ? celsius * 9 / 5 + 32 : celsius;
        return string.Create(CultureInfo.InvariantCulture, $"{Math.Round(value):0}°");
    }

    private static WidgetCardBody SystemMonitor(WidgetCard card, WidgetRenderContext ctx)
    {
        var width = WidgetLook.WidthOf(card);
        var rings = WidgetPayload.Str(card.Payload, "style", "sparkline") == "rings";
        var gauges = new List<(string Label, ProgressRing Ring, TextBlock Value)>();
        var row = WidgetLook.Row();
        row.Spacing = FlashTokens.Space.M;
        var names = width switch
        {
            WidgetWidth.Compact => new[] { "CPU", "RAM" },
            WidgetWidth.Medium => ["CPU", "RAM", "Disk"],
            _ => ["CPU", "RAM", "Disk", "Battery"],
        };
        var cpuText = WidgetLook.Hero("–");
        var spark = new Polyline
        {
            Stroke = WidgetLook.ToneBrush(card.AccentTone),
            StrokeThickness = FlashTokens.Widgets.RingStrokeWidth / 2,
            Height = FlashTokens.Widgets.SparklineHeight,
            Stretch = Stretch.Fill,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        UIElement body;
        if (rings || width == WidgetWidth.Compact)
        {
            foreach (var name in names)
            {
                var ring = new ProgressRing
                {
                    IsIndeterminate = false,
                    Minimum = 0,
                    Maximum = 100,
                    Width = FlashTokens.Widgets.RingGaugeSize,
                    Height = FlashTokens.Widgets.RingGaugeSize,
                    Foreground = WidgetLook.ToneBrush(card.AccentTone),
                    Background = WidgetLook.BrushOf("FlashFillControlBrush"),
                };
                var value = WidgetLook.Line("–", FlashTokens.Widgets.MicroFontSize, "FlashTextPrimaryBrush", strong: true);
                value.HorizontalAlignment = HorizontalAlignment.Center;
                var gauge = new Grid();
                gauge.Children.Add(ring);
                gauge.Children.Add(value);
                var label = WidgetLook.Line(name, FlashTokens.Widgets.MicroFontSize, "FlashTextTertiaryBrush");
                row.Children.Add(WidgetLook.Row(gauge, label));
                gauges.Add((name, ring, value));
            }
            body = row;
        }
        else
        {
            var left = WidgetLook.Row(cpuText, WidgetLook.Line("CPU", FlashTokens.Widgets.MicroFontSize, "FlashTextTertiaryBrush"));
            var grid = new Grid { ColumnSpacing = FlashTokens.Space.M };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.Children.Add(left);
            Grid.SetColumn(spark, 1);
            grid.Children.Add(spark);
            var mem = WidgetLook.Subtitle("");
            Grid.SetColumn(mem, 2);
            grid.Children.Add(mem);
            gauges.Add(("RAM", new ProgressRing(), mem));
            body = grid;
        }

        string Live()
        {
            if (ctx.Live?.System is not { } s)
            {
                return card.Badge;
            }
            cpuText.Text = Percent(s.CpuPercent);
            if (s.CpuHistory.Count > 1)
            {
                var points = new PointCollection();
                for (var i = 0; i < s.CpuHistory.Count; i++)
                {
                    points.Add(new Point(i, 100 - s.CpuHistory[i]));
                }
                spark.Points = points;
            }
            foreach (var (label, ring, value) in gauges)
            {
                int? v = label switch
                {
                    "CPU" => s.CpuPercent,
                    "RAM" => s.RamPercent,
                    "Disk" => s.DiskPercent,
                    _ => s.BatteryPercent,
                };
                ring.Value = v ?? 0;
                value.Text = v is { } n ? (rings || width == WidgetWidth.Compact ? n.ToString(CultureInfo.InvariantCulture) : $"RAM {Percent(n)}") : "–";
            }
            return s.CpuPercent >= Flash.Kit.SystemMonitor.TrayMonitorMetrics.HighLoadThreshold ? "Busy" : "Live";
        }

        return new WidgetCardBody(body, Live);
    }

    private static string Percent(int value) => string.Create(CultureInfo.InvariantCulture, $"{value}%");

    private static WidgetCardBody WorldClock(WidgetCard card, WidgetRenderContext ctx)
    {
        _ = ctx;
        var width = WidgetLook.WidthOf(card);
        var cities = WidgetPayload.Arr(card.Payload, "cities");
        var max = width switch
        {
            WidgetWidth.Compact => 2,
            WidgetWidth.Medium => 3,
            _ => 6,
        };
        var grid = new Grid { ColumnSpacing = FlashTokens.Space.M };
        var column = 0;
        foreach (var city in cities.Take(max))
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var working = WidgetPayload.Bool(city, "is_working_hours");
            var dot = WidgetLook.Line("●", FlashTokens.Widgets.MicroFontSize, working ? "FlashStatusSuccessBrush" : "FlashTextTertiaryBrush");
            var code = WidgetLook.Line(WidgetPayload.Str(city, "code"), FlashTokens.Widgets.MicroFontSize, "FlashTextTertiaryBrush", strong: true);
            var time = WidgetLook.Title(WidgetPayload.Str(city, "time"));
            var stack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            stack.Children.Add(WidgetLook.Row(dot, code));
            stack.Children.Add(time);
            Grid.SetColumn(stack, column++);
            grid.Children.Add(stack);
        }
        if (column == 0)
        {
            return new WidgetCardBody(WidgetLook.TitleBlock(card.Title, card.Subtitle), null);
        }
        return new WidgetCardBody(grid, null);
    }
}
