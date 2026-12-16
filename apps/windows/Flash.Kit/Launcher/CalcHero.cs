using Flash.Core;
using Flash.Kit.Actions;

namespace Flash.Kit.Launcher;

/// <summary>What the calculator hero shows for one answer row.</summary>
/// <param name="Category">The left column's label: an expression or a conversion.</param>
/// <param name="Expression">What was typed, without the rate note.</param>
/// <param name="Note">The rate source under the expression, or empty.</param>
/// <param name="Answer">The answer, as the row's title holds it.</param>
/// <param name="Label">The right column's label: the rate's freshness, or the plain result label.</param>
/// <param name="IsLive">Whether the label is a conversion's freshness, which carries the live dot.</param>
/// <param name="IsExpressionLong">Whether the expression takes the smaller type.</param>
/// <param name="IsAnswerLong">Whether the answer takes the smaller type.</param>
public sealed record CalcHeroContent(
    string Category,
    string Expression,
    string Note,
    string Answer,
    string Label,
    bool IsLive,
    bool IsExpressionLong,
    bool IsAnswerLong);

/// <summary>One styled run of a formatted calculator expression: an operand or a dimmed operator/keyword.</summary>
/// <param name="Text">Display text with typographic math symbols.</param>
/// <param name="IsOperator">Whether this piece is an operator or conversion word rendered in muted tone.</param>
public readonly record struct CalcHeroToken(string Text, bool IsOperator);

/// <summary>Pill badge labels and center caption for a <see cref="CalcHeroContent"/> card.</summary>
/// <param name="LeftBadge">Caption pill under the expression (e.g. "Expression" or "US Dollar").</param>
/// <param name="RightBadge">Caption pill under the answer (e.g. "Result" or "Turkish Lira").</param>
/// <param name="CenterCaption">Optional centered freshness/rate caption under the arrow.</param>
public sealed record CalcHeroPresentation(string LeftBadge, string RightBadge, string CenterCaption);

/// <summary>
/// The calculator and currency hero over the rows: the typed expression on the left, the answer large on the
/// right. The core writes the expression and the rate source into the subtitle (" · " between them) and the
/// rate's date or age into the accessory; the hero only splits them.
/// </summary>
public static class CalcHero
{
    /// <summary>The left label of a plain calculation.</summary>
    public const string ExpressionLabel = "EXPRESSION";

    /// <summary>The left label of a unit or currency conversion.</summary>
    public const string ConversionLabel = "CONVERSION";

    /// <summary>The right label when the answer carries no rate.</summary>
    public const string ResultLabel = "RESULT";

    private const string HintSeparator = "  ·  ";

    // Past these lengths the large type no longer fits its half of the card at the standard width.
    private const int LongAnswerLength = 15;
    private const int LongExpressionLength = 22;

    // The separators the core puts between the expression and its rate source.
    private static readonly string[] _noteSeparators = [" · ", " • "];

    // A conversion names its target with one of these words even when no rate is involved.
    private static readonly string[] _conversionWords = [" to ", " in ", " as "];

    /// <summary>The expression and the rate note of a calculator subtitle; the note is empty without one.</summary>
    public static (string Expression, string Note) Split(string subtitle)
    {
        var trimmed = subtitle.Trim();
        foreach (var separator in _noteSeparators)
        {
            var at = trimmed.IndexOf(separator, StringComparison.Ordinal);
            if (at > 0)
            {
                var expression = trimmed[..at].Trim();
                if (expression.Length > 0)
                {
                    return (expression, trimmed[(at + separator.Length)..].Trim());
                }
            }
        }
        return (trimmed, "");
    }

    /// <summary>The hero for an answer row; <paramref name="query"/> stands in for an empty subtitle.</summary>
    public static CalcHeroContent From(ResultRecord record, string query)
    {
        ArgumentNullException.ThrowIfNull(record);
        var (expression, note) = Split(record.Subtitle.Length > 0 ? record.Subtitle : query);
        if (expression.Length == 0)
        {
            expression = record.Title;
        }
        var lower = expression.ToLowerInvariant();
        var isConversion = note.Length > 0 || _conversionWords.Any(w => lower.Contains(w, StringComparison.Ordinal));
        var freshness = record.Accessory.Trim();
        var hasFreshness = freshness.Length > 0;
        return new CalcHeroContent(
            isConversion ? ConversionLabel : ExpressionLabel,
            expression,
            note,
            record.Title,
            hasFreshness ? freshness.ToUpperInvariant() : ResultLabel,
            hasFreshness && isConversion,
            expression.Length > LongExpressionLength,
            record.Title.Length > LongAnswerLength);
    }

    /// <summary>
    /// The line under the answer: Enter's and Ctrl+Enter's words from the answer row's own actions, each after its
    /// keys, so the hero promises exactly what the footer does. Empty when the row names no Enter action.
    /// </summary>
    public static string Hint(FooterWords words)
    {
        ArgumentNullException.ThrowIfNull(words);
        if (words.Enter is null)
        {
            return "";
        }
        var enter = $"{RowActionText.EnterCap} {words.Enter}";
        return words.Alternate is null || words.AlternateKeycaps.Count == 0
            ? enter
            : $"{enter}{HintSeparator}{string.Join(" ", words.AlternateKeycaps)} {words.Alternate}";
    }

    /// <summary>
    /// The block row the hero shows, or -1: the selected answer in the calculator scope, or a typed root query's
    /// top row when it is an answer. The home, other scopes and other row kinds have none.
    /// </summary>
    public static int RowOf(SearchSession session)
    {
        ArgumentNullException.ThrowIfNull(session);
        if (session.Block is not { Count: > 0 } block || session.IsHome)
        {
            return -1;
        }
        var row = session.Scope switch
        {
            SearchScope.Calculator => session.Selection,
            SearchScope.Root when session.Text.Trim().Length > 0 => 0,
            _ => -1,
        };
        return row >= 0 && row < block.Count && block.Record(row).Kind == RecordKinds.Calculator ? row : -1;
    }

    /// <summary>
    /// Whether the list below the hero suppresses <paramref name="calcRow"/> to avoid showing the exact same top
    /// calculation twice. Root search suppresses row 0; Calculator History keeps its browsable history list.
    /// </summary>
    public static bool SuppressesRow(SearchSession session, int calcRow)
    {
        ArgumentNullException.ThrowIfNull(session);
        return calcRow == 0 && session.Scope == SearchScope.Root;
    }

    /// <summary>
    /// Splits <paramref name="expression"/> into bright operand runs and muted operator/keyword runs with
    /// typographic symbols (<c>×</c>, <c>÷</c>, <c>−</c>).
    /// </summary>
    public static IReadOnlyList<CalcHeroToken> TokenizeExpression(string expression)
    {
        if (string.IsNullOrEmpty(expression))
        {
            return [];
        }
        var tokens = new List<CalcHeroToken>();
        var raw = expression.Trim();
        var i = 0;
        var operandStart = 0;

        void FlushOperand(int end)
        {
            if (end > operandStart)
            {
                tokens.Add(new CalcHeroToken(raw[operandStart..end], IsOperator: false));
            }
        }

        while (i < raw.Length)
        {
            // Conversion keywords surrounded by spaces (" to ", " in ", " as ", " of ").
            if (MatchKeyword(raw, i, out var kwLen))
            {
                FlushOperand(i);
                tokens.Add(new CalcHeroToken(raw[i..(i + kwLen)], IsOperator: true));
                i += kwLen;
                operandStart = i;
                continue;
            }
            var c = raw[i];
            if (c is '*' or '/' or '+' or '×' or '÷' or '−' || (c == '-' && i > 0 && raw[i - 1] == ' ' && i + 1 < raw.Length && raw[i + 1] == ' '))
            {
                var opStart = i;
                while (opStart > operandStart && raw[opStart - 1] == ' ')
                {
                    opStart--;
                }
                var opEnd = i + 1;
                while (opEnd < raw.Length && raw[opEnd] == ' ')
                {
                    opEnd++;
                }
                FlushOperand(opStart);
                var symbol = c switch
                {
                    '*' => "\u00D7",
                    '/' => "\u00F7",
                    '-' => "\u2212",
                    _ => c.ToString(),
                };
                var spaced = opStart < i || opEnd > i + 1 ? $" {symbol} " : $" {symbol} ";
                tokens.Add(new CalcHeroToken(spaced, IsOperator: true));
                i = opEnd;
                operandStart = i;
                continue;
            }
            i++;
        }
        FlushOperand(raw.Length);
        return tokens;
    }

    /// <summary>Derives crisp bottom pill labels and centered freshness caption for <paramref name="content"/>.</summary>
    public static CalcHeroPresentation Describe(CalcHeroContent content)
    {
        ArgumentNullException.ThrowIfNull(content);
        var isConversion = content.Category == ConversionLabel;
        var leftBadge = isConversion ? "Conversion" : "Expression";
        var rightBadge = "Result";
        if (isConversion)
        {
            var (fromUnit, toUnit) = ParseConversionUnits(content.Expression, content.Answer);
            if (fromUnit.Length > 0)
            {
                leftBadge = fromUnit;
            }
            if (toUnit.Length > 0)
            {
                rightBadge = toUnit;
            }
        }
        var center = "";
        if (content.IsLive && content.Label.Length > 0)
        {
            var label = TitleCaseFreshness(content.Label);
            center = content.Note.Length > 0 ? $"{label} \u00B7 {ShortenRateNote(content.Note)}" : label;
        }
        else if (content.Note.Length > 0)
        {
            center = ShortenRateNote(content.Note);
        }
        return new CalcHeroPresentation(leftBadge, rightBadge, center);
    }

    private static bool MatchKeyword(string raw, int index, out int length)
    {
        foreach (var kw in _highlightKeywords)
        {
            if (index + kw.Length <= raw.Length
                && raw.AsSpan(index, kw.Length).Equals(kw, StringComparison.OrdinalIgnoreCase))
            {
                length = kw.Length;
                return true;
            }
        }
        length = 0;
        return false;
    }

    private static readonly string[] _highlightKeywords = [" to ", " in ", " as ", " of "];

    private static (string From, string To) ParseConversionUnits(string expression, string answer)
    {
        var from = "";
        var to = "";
        var lower = expression.ToLowerInvariant();
        foreach (var sep in _conversionWords)
        {
            var at = lower.IndexOf(sep, StringComparison.Ordinal);
            if (at > 0)
            {
                var leftPart = expression[..at].Trim();
                var rightPart = expression[(at + sep.Length)..].Trim();
                from = UnitLabel(LastToken(leftPart));
                to = UnitLabel(FirstToken(rightPart));
                break;
            }
        }
        if (to.Length == 0)
        {
            to = UnitLabel(LastToken(answer));
        }
        return (from, to);
    }

    private static string LastToken(string text)
    {
        var trimmed = text.Trim();
        var end = trimmed.Length;
        while (end > 0 && !char.IsLetter(trimmed[end - 1]) && trimmed[end - 1] is not ('$' or '€' or '£' or '¥' or '₺'))
        {
            end--;
        }
        if (end == 0)
        {
            return "";
        }
        var start = end;
        while (start > 0 && (char.IsLetter(trimmed[start - 1]) || trimmed[start - 1] is '$' or '€' or '£' or '¥' or '₺'))
        {
            start--;
        }
        return trimmed[start..end];
    }

    private static string FirstToken(string text)
    {
        var trimmed = text.Trim();
        var start = 0;
        while (start < trimmed.Length && !char.IsLetter(trimmed[start]))
        {
            start++;
        }
        var end = start;
        while (end < trimmed.Length && char.IsLetter(trimmed[end]))
        {
            end++;
        }
        return end > start ? trimmed[start..end] : "";
    }

    private static string UnitLabel(string code) => code.ToUpperInvariant() switch
    {
        "USD" or "$" => "US Dollar",
        "EUR" or "€" => "Euro",
        "GBP" or "£" => "British Pound",
        "TRY" or "TL" or "₺" => "Turkish Lira",
        "JPY" or "¥" => "Japanese Yen",
        "CHF" => "Swiss Franc",
        "CAD" => "Canadian Dollar",
        "AUD" => "Australian Dollar",
        "CNY" or "RMB" => "Chinese Yuan",
        "INR" => "Indian Rupee",
        "KRW" => "South Korean Won",
        "BRL" => "Brazilian Real",
        "MXN" => "Mexican Peso",
        "SEK" => "Swedish Krona",
        "NOK" => "Norwegian Krone",
        "PLN" => "Polish Zloty",
        "BTC" => "Bitcoin",
        "ETH" => "Ethereum",
        "KM" => "Kilometers",
        "MI" or "MILE" or "MILES" => "Miles",
        "M" => "Meters",
        "CM" => "Centimeters",
        "MM" => "Millimeters",
        "FT" or "FEET" => "Feet",
        "IN" or "INCH" or "INCHES" => "Inches",
        "KG" => "Kilograms",
        "LB" or "LBS" => "Pounds",
        "OZ" => "Ounces",
        "G" => "Grams",
        "C" or "CELSIUS" => "Celsius",
        "F" or "FAHRENHEIT" => "Fahrenheit",
        "K" or "KELVIN" => "Kelvin",
        "GB" => "Gigabytes",
        "MB" => "Megabytes",
        "TB" => "Terabytes",
        "KB" => "Kilobytes",
        _ => "",
    };

    private static string TitleCaseFreshness(string raw)
    {
        var words = raw.ToLowerInvariant().Split(' ', StringSplitOptions.RemoveEmptyEntries);
        for (var i = 0; i < words.Length; i++)
        {
            var w = words[i];
            if (w.Length > 0 && char.IsLetter(w[0]))
            {
                words[i] = char.ToUpperInvariant(w[0]) + w[1..];
            }
        }
        return string.Join(' ', words);
    }

    private static string ShortenRateNote(string note) =>
        note.Replace("ECB reference rate via EUR", "ECB rate", StringComparison.OrdinalIgnoreCase);
}
