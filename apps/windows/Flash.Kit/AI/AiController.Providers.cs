using Flash.Kit.Support;

namespace Flash.Kit.AI;

/// <summary>Provider probes, model fetching and local discovery (each off the caller's thread, as the core waits on
/// the network in the call), the BYOK keys, and the attachments a prompt carries.</summary>
public sealed partial class AiController
{
    /// <summary>
    /// Asks the local servers and CLI agents (one provider, or all when empty) for their models. The state is read
    /// again on the caller's thread afterwards.
    /// </summary>
    public async Task<AiDiscovery?> DiscoverLocalModelsAsync(string provider = "")
    {
        var (json, error) = await SendOffThread(AiJson.Discover(provider)).ConfigureAwait(true);
        if (error is not null || json is null)
        {
            _status(error?.Message ?? "Local models could not be read");
            AppLog.Warn($"ai discovery refused kind={error?.Kind}");
            return null;
        }
        var found = AiJson.Discovery(json);
        _ = Refresh();
        _status(found.Reachable.Count == 0
            ? "No local model server answered"
            : $"Found {found.LocalCount} local model{(found.LocalCount == 1 ? "" : "s")}");
        return found;
    }

    /// <summary>Tests one provider's connection (with <paramref name="baseUrl"/> instead of the saved address when
    /// given); the result carries the latency or the kind of failure.</summary>
    public async Task<ProviderTestResult?> TestProviderAsync(string provider, string baseUrl = "")
    {
        var id = AiValues.ProviderId(provider);
        var (json, error) = await SendOffThread(AiJson.TestProvider(id, baseUrl)).ConfigureAwait(true);
        if (error is not null || json is null)
        {
            _status(error?.Message ?? "The provider could not be tested");
            AppLog.Warn($"ai provider test refused kind={error?.Kind}");
            return null;
        }
        var reply = AiJson.ProviderTest(json);
        _ = Refresh();
        _status(AiValues.ProbeLine(reply.Result));
        return reply.Result;
    }

    /// <summary>Lists one provider's models live (or every configured one when empty) and keeps them; other
    /// providers' models stay as they were.</summary>
    public async Task<AiFetchModelsReply?> FetchModelsAsync(string provider = "", string baseUrl = "")
    {
        var id = provider.Length == 0 ? "" : AiValues.ProviderId(provider);
        var (json, error) = await SendOffThread(AiJson.FetchModelsOp(id, baseUrl)).ConfigureAwait(true);
        if (error is not null || json is null)
        {
            _status(error?.Message ?? "Models could not be fetched");
            AppLog.Warn($"ai fetch models refused kind={error?.Kind}");
            return null;
        }
        var reply = AiJson.FetchModels(json);
        _ = Refresh();
        _status(reply.Errors.Count > 0 && reply.Fetched.Count == 0
            ? reply.Errors[0].Error
            : $"Fetched {reply.Total} model{(reply.Total == 1 ? "" : "s")}");
        return reply;
    }

    /// <summary>Saves a provider's API key in Windows Credential Manager through the core; the key is not kept.</summary>
    public bool SetApiKey(string provider, string key)
    {
        if (string.IsNullOrWhiteSpace(key))
        {
            _status("Paste a key first");
            return false;
        }
        var saved = Send(AiJson.SetApiKey(provider, key)) is { } json && AiJson.HasKey(json);
        if (saved)
        {
            _ = Refresh();
            _status("Key saved in Credential Manager");
        }
        return saved;
    }

    /// <summary>Deletes a provider's API key.</summary>
    public bool DeleteApiKey(string provider)
    {
        if (Send(AiJson.DeleteApiKey(provider)) is null)
        {
            return false;
        }
        _ = Refresh();
        _status("Key deleted");
        return true;
    }

    /// <summary>Reads a file the user picked or dropped as an attachment (a text file up to 32 KB, an image up to
    /// 8 MB), off the caller's thread. Null when the core refused it (a binary file, too large).</summary>
    public async Task<AiAttachment?> ReadAttachmentFileAsync(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return null;
        }
        var (json, error) = await SendOffThread(AiJson.ReadAttachmentFile(path)).ConfigureAwait(true);
        if (error is not null || json is null)
        {
            // The core's line names the limit; the path is never logged.
            _status(error?.Message ?? "The file could not be attached");
            AppLog.Warn($"ai attachment refused kind={error?.Kind}");
            return null;
        }
        return AiJson.Attachment(json);
    }
}
