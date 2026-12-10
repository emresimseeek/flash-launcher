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
}
