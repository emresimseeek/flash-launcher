using System.Text;
using Flash.Core;

namespace Flash.Kit.Plugins;

/// <summary>How a paragraph of the split pane's detail is drawn.</summary>
public enum DetailParagraphKind
{
    /// <summary>Plain text.</summary>
    Body,
    /// <summary>A title or heading.</summary>
    Heading,
    /// <summary>A quote, drawn in the secondary tone.</summary>
    Note,
    /// <summary>A code block, drawn on a card.</summary>
    Code,
}

/// <summary>One paragraph of the detail's content.</summary>
public sealed record DetailParagraph(DetailParagraphKind Kind, string Text);

/// <summary>One metadata pair of the detail.</summary>
public sealed record DetailPair(string Label, string Value);

/// <summary>The split pane's detail, split into the content and the metadata pairs shown below it.</summary>
public sealed record SplitDetailLayout(IReadOnlyList<DetailParagraph> Content, IReadOnlyList<DetailPair> Metadata)
{
    // The core's document block kinds and the style bit it puts on a metadata pair's label run.
    private const ushort TitleBlock = 1;
    private const ushort MetaBlock = 2;
    private const ushort HeadingBlock = 4;
    private const ushort QuoteBlock = 5;
    private const ushort CodeBlock = 7;
    private const uint MetaLabelStyle = 512;

    /// <summary>True when there is nothing to show.</summary>
    public bool IsEmpty => Content.Count == 0 && Metadata.Count == 0;

    /// <summary>Splits the core's document runs.</summary>
    public static SplitDetailLayout From(IReadOnlyList<DocRun> runs)
    {
        var content = new List<DetailParagraph>();
        var metadata = new List<DetailPair>();
        var i = 0;
        while (i < runs.Count)
        {
            var blockNo = runs[i].BlockNo;
            var block = runs[i].Block;
            var label = new StringBuilder();
            var text = new StringBuilder();
            for (; i < runs.Count && runs[i].BlockNo == blockNo; i++)
            {
                _ = (block == MetaBlock && (runs[i].Style & MetaLabelStyle) != 0 ? label : text).Append(runs[i].Text);
            }
            if (block == MetaBlock)
            {
                // A pair keeps its label even without a value: the label alone still says something.
                if (label.Length > 0 || text.Length > 0)
                {
                    metadata.Add(new DetailPair(label.ToString().Trim(), text.ToString().Trim()));
                }
                continue;
            }
            var joined = text.ToString().TrimEnd();
            if (joined.Trim().Length > 0)
            {
                content.Add(new DetailParagraph(KindOf(block), joined));
            }
        }
        return new SplitDetailLayout(content, metadata);
    }

    private static DetailParagraphKind KindOf(ushort block) => block switch
    {
        TitleBlock or HeadingBlock => DetailParagraphKind.Heading,
        QuoteBlock => DetailParagraphKind.Note,
        CodeBlock => DetailParagraphKind.Code,
        _ => DetailParagraphKind.Body,
    };
}
