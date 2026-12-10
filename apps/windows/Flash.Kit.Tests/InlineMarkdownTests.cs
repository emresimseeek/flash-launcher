using Flash.Kit.Notes;

namespace Flash.Kit.Tests;

public sealed class InlineMarkdownTests
{
    private static string Show(string text) => string.Join(" | ", InlineMarkdown.Parse(text).Select(s =>
        $"{s.Text}:{s.Style}{(s.Link is { } link ? "@" + link.OriginalString : "")}"));

    [Theory]
    [InlineData("plain words", "plain words:None")]
    [InlineData("a **bold** b", "a :None | bold:Bold |  b:None")]
    [InlineData("__bold__", "bold:Bold")]
    [InlineData("an *italic* word", "an :None | italic:Italic |  word:None")]
    [InlineData("_italic_", "italic:Italic")]
    [InlineData("***both***", "both:Bold, Italic")]
    [InlineData("**bold *and italic***", "bold :Bold | and italic:Bold, Italic")]
    [InlineData("~~gone~~ here", "gone:Strikethrough |  here:None")]
    [InlineData("run `code` now", "run :None | code:Code |  now:None")]
    [InlineData("``a ` b``", "a ` b:Code")]
    [InlineData("` x `", "x:Code")]
    [InlineData("`**not bold**`", "**not bold**:Code")]
    public void StylesBecomeRuns(string text, string expected) => Assert.Equal(expected, Show(text));

    [Theory]
    [InlineData("2 * 3 * 4", "2 * 3 * 4:None")]
    [InlineData("snake_case_name", "snake_case_name:None")]
    [InlineData("**open only", "**open only:None")]
    [InlineData("`unclosed", "`unclosed:None")]
    [InlineData("~single~", "~single~:None")]
    [InlineData("**** four", "**** four:None")]
    [InlineData(@"\*not italic\*", "*not italic*:None")]
    [InlineData("[no target]", "[no target]:None")]
    public void UnpairedMarkersStayAsTyped(string text, string expected) => Assert.Equal(expected, Show(text));

    [Theory]
    [InlineData("see [the docs](https://example.com/docs) now", "see :None | the docs:None@https://example.com/docs |  now:None")]
    [InlineData("[**bold link**](https://example.com \"Title\")", "bold link:Bold@https://example.com")]
    [InlineData("<https://example.com/a>", "https://example.com/a:None@https://example.com/a")]
    [InlineData("[mail](mailto:me@example.com)", "mail:None@mailto:me@example.com")]
    [InlineData("[Rust](https://en.wikipedia.org/wiki/Rust_(language)) here", "Rust:None@https://en.wikipedia.org/wiki/Rust_(language) |  here:None")]
    [InlineData("[t](https://example.com bad title)", "[t](https://example.com bad title):None")]
    [InlineData("**[bold](https://example.com)**", "bold:Bold@https://example.com")]
    public void WebAndMailLinksLink(string text, string expected) => Assert.Equal(expected, Show(text));

    [Theory]
    [InlineData("[run](file:///C:/Windows/notepad.exe)", "run:None")]
    [InlineData("[x](javascript:alert(1))", "x:None")]
    [InlineData("<file:///C:/x>", "<file:///C:/x>:None")]
    public void OtherAddressesNeverLink(string text, string expected) => Assert.Equal(expected, Show(text));

    [Theory]
    [InlineData("*a **b** c*", "a :Italic | b:Bold, Italic |  c:Italic")]
    [InlineData("*foo**bar**baz*", "foo:Italic | bar:Bold, Italic | baz:Italic")]
    [InlineData("a*b*c", "a:None | b:Italic | c:None")]
    [InlineData("*[a* b](https://example.com)", "*:None | a* b:None@https://example.com")]
    public void EmphasisNestsAsCommonMarkDoes(string text, string expected) => Assert.Equal(expected, Show(text));

    [Fact]
    public void EmptyTextHasNoRuns() => Assert.Empty(InlineMarkdown.Parse(""));

    public static TheoryData<string> HostileLines => new()
    {
        string.Concat(Enumerable.Repeat("*a ", 3000)),
        string.Concat(Enumerable.Repeat("_a ", 3000)),
        string.Concat(Enumerable.Repeat("**a ", 2500)),
        string.Concat(Enumerable.Repeat("~~a ", 2500)),
        new string('*', 9000),
        new string('[', 9000),
        string.Concat(Enumerable.Repeat("[a](", 2500)),
        string.Concat(Enumerable.Repeat("[a](b ", 1500)),
        new string('<', 9000),
        string.Concat(Enumerable.Repeat("<a", 4000)) + ">",
        new string('`', 9000),
        string.Concat(Enumerable.Range(1, 130).Select(k => new string('`', k) + "x")),
        string.Concat(Enumerable.Repeat("(", 4000)) + "[",
    };

    // Typed text must never stall the preview: each line here is parsed in one pass and stays as typed.
    [Theory]
    [MemberData(nameof(HostileLines))]
    public void HostileLinesStayAsTypedAndParseQuickly(string text)
    {
        var watch = System.Diagnostics.Stopwatch.StartNew();
        var spans = InlineMarkdown.Parse(text);
        watch.Stop();
        Assert.Equal(text, string.Concat(spans.Select(s => s.Text)));
        Assert.All(spans, s => Assert.Equal(InlineStyle.None, s.Style));
        Assert.True(watch.Elapsed < TimeSpan.FromSeconds(2), $"took {watch.Elapsed}");
    }

    [Fact]
    public void DeeplyNestedPairsResolveQuickly()
    {
        var watch = System.Diagnostics.Stopwatch.StartNew();
        Assert.Equal("a:Bold", Show(new string('*', 4000) + "a" + new string('*', 4000)));
        Assert.Equal("x:None", Show("[x](" + new string('(', 3000) + new string(')', 3000) + ")"));
        Assert.Equal("a:Italic", Show(string.Concat(Enumerable.Repeat("_", 1)) + "a" + "_"));
        watch.Stop();
        Assert.True(watch.Elapsed < TimeSpan.FromSeconds(2), $"took {watch.Elapsed}");
    }

    [Fact]
    public void TextPastTheCapIsDrawnAsTyped()
    {
        var text = new string('x', InlineMarkdown.MaxLength - 2) + "**bold**";
        var spans = InlineMarkdown.Parse(text);
        Assert.Equal(text, string.Concat(spans.Select(s => s.Text)));
        Assert.Equal("**bold**", spans[^1].Text[^8..]);
        Assert.Equal(InlineStyle.None, spans[^1].Style);
    }
}
