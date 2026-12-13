using System.Buffers;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.Migrator;

/// <summary>
/// Reads core 30-Second Full Migrator JSON responses and builds JSON commands using source-generated
/// metadata and <see cref="Utf8JsonWriter"/> (zero reflection under NativeAOT).
/// </summary>
public static class MigratorJson
{
    /// <summary>Parses a <c>formats</c> response.</summary>
    public static MigratorFormatsResult Formats(string json) =>
        JsonSerializer.Deserialize(json, MigratorJsonContext.Default.MigratorFormatsResult) ?? new MigratorFormatsResult();

    /// <summary>Parses a <c>preview</c> response.</summary>
    public static MigratorPreviewReport Preview(string json) =>
        JsonSerializer.Deserialize(json, MigratorJsonContext.Default.MigratorPreviewReport) ?? new MigratorPreviewReport();

    /// <summary>Parses an <c>apply</c> response.</summary>
    public static MigratorApplyReport Apply(string json) =>
        JsonSerializer.Deserialize(json, MigratorJsonContext.Default.MigratorApplyReport) ?? new MigratorApplyReport();

    /// <summary>Builds <c>{"op":"formats"}</c>.</summary>
    public static string FormatsCommand() => Command("formats", _ => { });

    /// <summary>Builds a <c>preview</c> command JSON payload.</summary>
    public static string PreviewCommand(MigratorRequest request) => RequestCommand("preview", request);

    /// <summary>Builds an <c>apply</c> command JSON payload.</summary>
    public static string ApplyCommand(MigratorRequest request) => RequestCommand("apply", request);

    private static string RequestCommand(string op, MigratorRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        return Command(op, w =>
        {
            if (!string.IsNullOrWhiteSpace(request.Format))
            {
                w.WriteString("format", request.Format.Trim());
            }
            if (!string.IsNullOrEmpty(request.Path))
            {
                w.WriteString("path", request.Path);
            }
            else if (!string.IsNullOrEmpty(request.Content))
            {
                w.WriteString("content", request.Content);
            }
            else if (!string.IsNullOrEmpty(request.ContentBase64))
            {
                w.WriteString("content_base64", request.ContentBase64);
            }
            if (!string.IsNullOrEmpty(request.Passphrase))
            {
                w.WriteString("passphrase", request.Passphrase);
            }
            if (!string.IsNullOrWhiteSpace(request.ConflictPolicy))
            {
                w.WriteString("conflict_policy", request.ConflictPolicy.Trim());
            }
            var include = request.Include ?? MigratorCategoryInclude.All();
            w.WriteStartObject("include");
            w.WriteBoolean("snippets", include.Snippets);
            w.WriteBoolean("quicklinks", include.Quicklinks);
            w.WriteBoolean("aliases", include.Aliases);
            w.WriteBoolean("hotkeys", include.Hotkeys);
            w.WriteBoolean("window_layouts", include.WindowLayouts);
            w.WriteEndObject();
        });
    }

    private static string Command(string op, Action<Utf8JsonWriter> writeFields)
    {
        var buffer = new ArrayBufferWriter<byte>(256);
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            writer.WriteString("op", op);
            writeFields(writer);
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }
}
