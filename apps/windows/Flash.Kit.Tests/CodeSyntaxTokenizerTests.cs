using System.Diagnostics;
using Flash.Kit.FilePeek;

namespace Flash.Kit.Tests;

/// <summary>
/// The fenced-code colouring: lossless runs in order, language-aware comments, strings that end even when
/// unterminated, merged neighbours, and linear time on a large block.
/// </summary>
public sealed class CodeSyntaxTokenizerTests
{
    private static List<(CodeTokenKind Kind, string Text)> Runs(string code, string language) =>
        [.. CodeSyntaxTokenizer.Tokenize(code, language).Select(t => (t.Kind, code.Substring(t.Start, t.Length)))];

    private static CodeTokenKind KindOf(string code, string language, string piece) =>
        Runs(code, language).First(r => r.Text.Contains(piece, StringComparison.Ordinal)).Kind;

    private static void AssertLossless(string code, string language)
    {
        var tokens = CodeSyntaxTokenizer.Tokenize(code, language);
        var at = 0;
        foreach (var t in tokens)
        {
            Assert.Equal(at, t.Start);
            Assert.True(t.Length > 0);
            at += t.Length;
        }
        Assert.Equal(code.Length, at);
        for (var i = 1; i < tokens.Count; i++)
        {
            Assert.NotEqual(tokens[i - 1].Kind, tokens[i].Kind);
        }
    }

    [Theory]
    [InlineData("csharp", "public sealed class Greeter { // hi\n  [Obsolete] string Name => \"x\\\"y\"; int n = 0x1F; }")]
    [InlineData("python", "def f(x):\n    # note\n    return f'{x}' + \"\"\"doc\nmore\"\"\" @ 3.14\n")]
    [InlineData("rust", "fn main<'a>(s: &'a str) -> char { let c = 'x'; /* open")]
    [InlineData("sql", "SELECT id, name FROM users -- active\nWHERE age > 30;")]
    [InlineData("", "\"unterminated\nnext line `tick")]
    [InlineData("js", "")]
    [InlineData("ts", "@Component({ a: 1 }) export class App { x = this.y.z; }")]
    public void RunsCoverTheTextExactlyInOrder(string language, string code) => AssertLossless(code, language);

    [Fact]
    public void KeywordsTypesStringsNumbersAttributesAndCommentsAreTold()
    {
        const string Code = "public class Greeter { [Obsolete] string Name = \"hi\"; int n = 42; } // done";
        Assert.Equal(CodeTokenKind.Keyword, KindOf(Code, "csharp", "public"));
        Assert.Equal(CodeTokenKind.Type, KindOf(Code, "csharp", "Greeter"));
        Assert.Equal(CodeTokenKind.Type, KindOf(Code, "csharp", "Obsolete"));
        Assert.Equal(CodeTokenKind.String, KindOf(Code, "csharp", "\"hi\""));
        Assert.Equal(CodeTokenKind.Number, KindOf(Code, "csharp", "42"));
        Assert.Equal(CodeTokenKind.Comment, KindOf(Code, "csharp", "// done"));
        Assert.Equal(CodeTokenKind.Attribute, KindOf("@dataclass\nclass P: pass", "python", "@dataclass"));
        Assert.Equal(CodeTokenKind.Attribute, KindOf("value.length", "js", "length"));
        Assert.Equal(CodeTokenKind.Plain, KindOf("MAX_SIZE = 3", "py", "MAX_SIZE"));
    }

    [Fact]
    public void CommentMarkersFollowTheLanguage()
    {
        // '#' is code in C# and CSS, a comment in Python and shell; '//' is code (floor division) in Python.
        Assert.NotEqual(CodeTokenKind.Comment, KindOf("#region Setup", "csharp", "region"));
        Assert.NotEqual(CodeTokenKind.Comment, KindOf("a { color: #fff; }", "css", "fff"));
        Assert.Equal(CodeTokenKind.Comment, KindOf("x = 1 # set x", "python", "# set x"));
        Assert.Equal(CodeTokenKind.Comment, KindOf("ls -la # list", "bash", "# list"));
        Assert.NotEqual(CodeTokenKind.Comment, KindOf("half = n // 2", "python", "2"));
        Assert.Equal(CodeTokenKind.Comment, KindOf("SELECT 1 -- one", "sql", "-- one"));
        Assert.Equal(CodeTokenKind.Keyword, KindOf("select 1", "sql", "select"));
        Assert.NotEqual(CodeTokenKind.Comment, KindOf("i--; x = a - -b;", "c", "x"));
    }

    [Fact]
    public void UnterminatedStringsAndCommentsEndInsteadOfOverrunning()
    {
        var runs = Runs("let s = \"open\nlet t = 1;", "js");
        Assert.Contains((CodeTokenKind.String, "\"open"), runs);
        Assert.Contains((CodeTokenKind.Keyword, "let"), runs.Skip(3));
        Assert.Equal(CodeTokenKind.Comment, Runs("a /* still streaming", "c")[^1].Kind);
        Assert.Equal(CodeTokenKind.String, Runs("x = \"a\\", "py")[^1].Kind);
    }

    [Fact]
    public void RustLifetimesAreNotCharacterLiterals()
    {
        var runs = Runs("fn f<'a>(c: char) { let x = 'y'; }", "rust");
        Assert.Contains((CodeTokenKind.Attribute, "'a"), runs);
        Assert.Contains((CodeTokenKind.String, "'y'"), runs);
    }

    [Fact]
    public void EveryKindHasAThemeBrushAndCommentsAreQuiet()
    {
        foreach (var kind in Enum.GetValues<CodeTokenKind>())
        {
            Assert.StartsWith("Flash", CodeSyntaxTokenizer.BrushKeyOf(kind), StringComparison.Ordinal);
            Assert.EndsWith("Brush", CodeSyntaxTokenizer.BrushKeyOf(kind), StringComparison.Ordinal);
        }
        Assert.Equal("FlashTextTertiaryBrush", CodeSyntaxTokenizer.BrushKeyOf(CodeTokenKind.Comment));
        Assert.Equal(Enum.GetValues<CodeTokenKind>().Length, Enum.GetValues<CodeTokenKind>().Select(CodeSyntaxTokenizer.BrushKeyOf).Distinct().Count());
    }

    [Fact]
    public void ALargeBlockTokenizesInLinearTime()
    {
        const string Line = "    public static int Add(int a, int b) => a + b; // \"sum\" of 0x2A and 'c'\n";
        var big = string.Concat(Enumerable.Repeat(Line, 20_000));
        // Pathological inputs a backtracking matcher chokes on: long runs of quotes, slashes and stars.
        var hostile = new string('"', 50_000) + new string('/', 50_000) + "/*" + new string('*', 50_000);
        _ = CodeSyntaxTokenizer.Tokenize(Line, "csharp");
        var clock = Stopwatch.StartNew();
        AssertLossless(big, "csharp");
        AssertLossless(hostile, "csharp");
        Assert.True(clock.Elapsed < TimeSpan.FromSeconds(2), $"took {clock.Elapsed}");
    }
}
