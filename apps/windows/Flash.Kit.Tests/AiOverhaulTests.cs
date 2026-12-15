using System.Text.Json;
using Flash.Core;
using Flash.Kit.AI;
using Flash.Kit.App;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>The AI overhaul in the Kit: the new wire shapes through the source-generated serializer, the routes and
/// usable models, the new chat and provider calls, streams kept apart by id, the settings page's tabs and delayed
/// save, and the Selection AI palette.</summary>
public sealed class AiOverhaulTests
{
    private const string SecretKey = "sk-flash-overhaul-0123456789";

    private static (Flash.Core.Core Core, CoreClient Client) RealCore(Scratch scratch)
    {
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        return (core, new CoreClient(core));
    }

    private static AiController Controller(IAiCore core)
    {
        var ai = new AiController(core, new FakeAiHost(), _ => { });
        _ = ai.Refresh();
        return ai;
    }

    // Values.

    [Fact]
    public void TheCustomEndpointKeepsItsId()
    {
        Assert.Equal(AiValues.CustomOpenAi, AiValues.ProviderId("custom_openai"));
        Assert.Equal(AiValues.CustomOpenAi, AiValues.ProviderId("custom-openai"));
        Assert.Equal("openrouter", AiValues.ProviderId("open_router"));
    }

    [Theory]
    [InlineData("", true)]
    [InlineData("https://api.example.com/v1", true)]
    [InlineData("http://api.example.com/v1", false)]
    [InlineData("https://localhost:8080", false)]
    [InlineData("https://127.0.0.1", false)]
    [InlineData("not a url", false)]
    public void OnlyAnHttpsServiceIsACustomEndpoint(string url, bool valid) => Assert.Equal(valid, AiValues.IsValidCustomOpenAiUrl(url));

    [Theory]
    [InlineData("/Fix-It!", "fix-it")]
    [InlineData("  my_cmd ", "my_cmd")]
    [InlineData("/", "")]
    public void ASlugIsKeptAsTheCoreKeepsIt(string typed, string slug) => Assert.Equal(slug, AiValues.Slug(typed));

    [Fact]
    public void OutputModesAndHotkeysMapLikeTheCore()
    {
        Assert.Equal("replace", AiValues.OutputMode("Replace"));
        Assert.Equal("inline", AiValues.OutputMode("bogus"));
        Assert.Equal("ai.quick_fix", AiValues.HotkeyCommand("builtin.fix_spelling"));
        Assert.Equal("ai.custom.cmd-1", AiValues.HotkeyCommand("cmd-1"));
        Assert.Equal("builtin.translate", AiValues.BuiltinCommandFor("ai_translate"));
        Assert.Equal("builtin.make_concise", AiValues.BuiltinCommandFor("ai_make_concise"));
    }

    [Fact]
    public void AProbeSaysItsLatencyOrItsErrorKind()
    {
        Assert.Equal("Connected · 42 ms · 3 models", AiValues.ProbeLine(new ProviderTestResult { Ok = true, LatencyMs = 42, ModelCount = 3 }));
        Assert.Equal("Key rejected", AiValues.ProbeLine(new ProviderTestResult { ErrorKind = "auth" }));
        Assert.Equal("Unreachable", AiValues.ProbeLine(new ProviderTestResult { ErrorKind = "network" }));
    }

    // Wire shapes, read through the source-generated context.

    [Fact]
    public void TheStateReadsRoutingProbesAndActiveStreams()
    {
        const string Json = """
            {"enabled":true,"default_provider":"ollama","effective_default_provider":"openai","effective_default_model":"gpt-4o-mini",
             "routing":{"quick_provider":"gemini","quick_model":"m","quick_prefix_enabled":false,"quick_inline_mode":false,
                        "custom_openai_name":"Groq","custom_openai_url":"https://api.groq.com/openai/v1","chat_pinned":true,
                        "chat_send_on_enter":false,"auto_mcp_tools":false,"mcp_allow_readonly_session":true},
             "providers":[{"id":"openai","name":"OpenAI","has_key":true,"reachable":true,"latency_ms":120,"model_count":5,
                           "supports_tools":true,"supports_vision":true,"last_error_kind":"ok","last_message":"Connected"}],
             "active_streams":[{"stream_id":4,"status":"streaming","mode":"chat","chat_id":"c1"}]}
            """;
        var state = AiJson.State(Json);
        Assert.Equal("openai", state.EffectiveDefaultProvider);
        Assert.Equal("Groq", state.Routing.CustomOpenAiName);
        Assert.False(state.Routing.QuickPrefixEnabled);
        Assert.True(state.Routing.McpAllowReadonlySession);
        var provider = Assert.Single(state.Providers);
        Assert.Equal(120UL, provider.LatencyMs);
        Assert.True(provider.IsReady);
        Assert.Equal(4UL, Assert.Single(state.ActiveStreams).StreamId);
        Assert.NotEqual(AiJson.State(Json.Replace("Groq", "Other", StringComparison.Ordinal)).ConfigFingerprint(), state.ConfigFingerprint());
    }

    [Fact]
    public void MessagesCarryToolEventsAndAttachments()
    {
        const string Json = """
            {"chat":{"id":"c","title":"T","readonly_tools_allowed":true},
             "messages":[{"id":"m","role":"assistant","content":"x",
               "tool_events":[{"call_id":"k","server":"flash","tool":"notes","status":"completed","summary":"ok","duration_ms":9}],
               "attachments":[{"kind":"file","label":"a.txt","mime":"text/plain","size_bytes":12}]}]}
            """;
        var detail = AiJson.ChatDetail(Json);
        Assert.True(detail.Chat.ReadonlyToolsAllowed);
        var message = Assert.Single(detail.Messages);
        Assert.Equal(9UL, Assert.Single(message.ToolEvents).DurationMs);
        Assert.Equal("a.txt", Assert.Single(message.Attachments).Label);
    }

    [Fact]
    public void TheNewAnswersRoundTrip()
    {
        var test = AiJson.ProviderTest("""{"provider":"openai","result":{"ok":false,"latency_ms":7,"model_count":0,"error_kind":"auth","message":"401"},"providers":[]}""");
        Assert.Equal("auth", test.Result.ErrorKind);
        var fetch = AiJson.FetchModels("""{"fetched":[{"provider":"openai","count":3}],"errors":[{"provider":"gemini","error":"no key"}],"providers":[],"models":[{"id":"m","provider":"open_ai"}]}""");
        Assert.Equal(3, fetch.Total);
        Assert.Equal("openai", Assert.Single(fetch.Models).ProviderId);
        Assert.Equal("# T", AiJson.ChatExport("""{"chat_id":"c","title":"T","markdown":"# T"}""").Markdown);
        var file = AiJson.Attachment("""{"kind":"file","label":"n.md","mime":"text/markdown","size_bytes":4,"truncated":true,"content":"abcd"}""");
        Assert.True(file.Truncated);
        Assert.False(file.IsImage);
        Assert.Equal("fixed", AiJson.CleanedText("""{"text":"fixed"}"""));
        var command = JsonSerializer.Deserialize("""{"id":"c","slug":"fix","output_mode":"replace"}""", AiJsonContext.Default.AiCommand)!;
        Assert.Equal("fix", command.Slug);
        Assert.Equal("replace", command.OutputMode);
    }

    [Fact]
    public void AnAskCarriesAttachmentsToolsAndTheWindow()
    {
        var json = AiJson.Ask(new AiAsk
        {
            Prompt = "p",
            Attachments = [new AiAttachment { Kind = "image", Label = "Pasted image", Content = "AAAA", Mime = "image/png" }],
            McpServers = ["github"],
            UseMcp = true,
            FrontApp = "Editor",
            WindowTitle = "notes.txt",
        });
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        Assert.Equal("image", root.GetProperty("attachments")[0].GetProperty("kind").GetString());
        Assert.Equal("github", root.GetProperty("mcp_servers")[0].GetString());
        Assert.True(root.GetProperty("use_mcp").GetBoolean());
        Assert.Equal("Editor", root.GetProperty("front_app").GetString());
        Assert.Equal("notes.txt", root.GetProperty("window_title").GetString());
    }

    [Fact]
    public void TheChatOpsNameTheChatAndTheMessage()
    {
        Assert.Contains("\"chat_id\":\"c\"", AiJson.ChatRegenerate("c", "openai", "m"), StringComparison.Ordinal);
        var edit = AiJson.ChatEditMessage("c", "m1", "  new  ");
        Assert.Contains("\"message_id\":\"m1\"", edit, StringComparison.Ordinal);
        Assert.Contains("\"content\":\"new\"", edit, StringComparison.Ordinal);
        Assert.Contains("\"op\":\"chat_delete_message\"", AiJson.ChatDeleteMessage("c", "m1"), StringComparison.Ordinal);
        Assert.Contains("\"allow\":true", AiJson.ChatAllowReadonlyTools("c", true), StringComparison.Ordinal);
        Assert.Contains("\"decision\":\"allow_readonly_session\"", AiJson.ToolDecision(3, "k", AiToolDecision.AllowReadOnlySession), StringComparison.Ordinal);
        Assert.Contains("\"stream_id\":9", AiJson.StreamSnapshot(9), StringComparison.Ordinal);
        Assert.DoesNotContain("stream_id", AiJson.Cancel(0), StringComparison.Ordinal);
    }

    // Streams kept apart.

    [Fact]
    public void TwoStreamsAreReadAndStoppedByTheirOwnIds()
    {
        var texts = new Dictionary<ulong, string> { [5] = "quick", [6] = "chat" };
        var next = 5UL;
        var core = new ScriptedAi
        {
            Answer = cmd =>
            {
                if (cmd.Contains("\"op\":\"ask\"", StringComparison.Ordinal) || cmd.Contains("\"op\":\"chat_send\"", StringComparison.Ordinal))
                {
                    var id = next++;
                    return $$"""{"stream_id":{{id}},"status":"streaming","mode":"quick"}""";
                }
                foreach (var (id, text) in texts)
                {
                    if (cmd.Contains($"\"stream_id\":{id}", StringComparison.Ordinal))
                    {
                        var status = cmd.Contains("\"op\":\"cancel\"", StringComparison.Ordinal) ? "cancelled" : "streaming";
                        return $$"""{"stream_id":{{id}},"status":"{{status}}","text":"{{text}}"}""";
                    }
                }
                return null;
            },
        };
        var ai = Controller(core);
        var quick = ai.Ask(new AiAsk { Prompt = "a" })!;
        var chat = ai.SendChat("", new AiAsk { Prompt = "b" })!;
        Assert.Equal([5UL, 6UL], new[] { quick.StreamId, chat.StreamId });

        _ = ai.OnCoreChanged();
        Assert.Equal("quick", ai.StreamOf(5).Text);
        Assert.Equal("chat", ai.StreamOf(6).Text);
        Assert.Equal(6UL, ai.Stream.StreamId);

        ai.Cancel(5);
        Assert.Contains(core.Sent, s => s.Contains("\"op\":\"cancel\"", StringComparison.Ordinal) && s.Contains("\"stream_id\":5", StringComparison.Ordinal));
        Assert.Equal(AiValues.StatusCancelled, ai.StreamOf(5).Status);
        Assert.True(ai.StreamOf(6).IsStreaming);
    }

    [Fact]
    public void AStreamTheCoreForgotStopsInsteadOfStreamingForever()
    {
        var core = new ScriptedAi
        {
            Answer = cmd => cmd.Contains("\"op\":\"ask\"", StringComparison.Ordinal)
                ? """{"stream_id":3,"status":"streaming"}"""
                : cmd.Contains("stream_snapshot", StringComparison.Ordinal) ? throw new FlashException(FlashErrorKind.NotFound, "ai stream not found", "") : null,
        };
        var ai = Controller(core);
        _ = ai.Ask(new AiAsk { Prompt = "a" });
        _ = ai.OnCoreChanged();
        Assert.Equal(AiValues.StatusCancelled, ai.StreamOf(3).Status);
    }

    [Fact]
    public void AMutatingToolIsNeverAllowedForTheWholeChat()
    {
        var core = new ScriptedAi
        {
            StateJson = """{"enabled":true,"stream":{"stream_id":8,"status":"awaiting_tool_approval","pending_tool_calls":[{"call_id":"w","is_mutating":true},{"call_id":"r","is_mutating":false}]}}""",
        };
        var ai = Controller(core);
        Assert.False(ai.DecideToolCall(8, "w", AiToolDecision.AllowReadOnlySession));
        Assert.DoesNotContain(core.Sent, s => s.Contains("allow_readonly_session", StringComparison.Ordinal));
        Assert.True(ai.DecideToolCall(8, "r", AiToolDecision.AllowReadOnlySession));
        Assert.Contains(core.Sent, s => s.Contains("allow_readonly_session", StringComparison.Ordinal));
    }

    [Fact]
    public void QuickFixPastesTheCleanedAnswer()
    {
        var core = new ScriptedAi
        {
            StreamJson = ScriptedAi.Stream(4, "streaming"),
            Answer = cmd => cmd.Contains("clean_replacement", StringComparison.Ordinal) ? """{"text":"fixed text"}""" : null,
        };
        var host = new FakeAiHost { Selection = "fixd txt" };
        var ai = new AiController(core, host, _ => { });
        _ = ai.Refresh();
        ai.QuickFix();
        core.StreamJson = ScriptedAi.Stream(4, "done", "```\\nfixed text\\n```");
        _ = ai.OnCoreChanged();
        Assert.Equal(["fixed text"], host.Pasted);
    }

    // Over the real core.

    [Fact]
    public void UsableModelsAreOnlyThoseOfReadyProviders()
    {
        using var scratch = new Scratch("ai-usable");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var ai = Controller(new CoreAi(client));
            Assert.All(ai.UsableModels, m => Assert.True(ai.Current.ProviderOf(m.ProviderId)!.IsReady));
            Assert.DoesNotContain(ai.UsableModels, m => m.ProviderId == "openai");

            Assert.True(ai.SetApiKey("openai", SecretKey));
            Assert.Contains(ai.UsableModels, m => m.ProviderId == "openai");
            Assert.DoesNotContain(ai.UsableModels, m => m.ProviderId == "gemini");
            Assert.DoesNotContain(SecretKey, client.AiStateJson(), StringComparison.Ordinal);
        }
    }

    [Fact]
    public void TheStateCarriesTheRoutingDefaultsAndTheCustomEndpoint()
    {
        using var scratch = new Scratch("ai-routing");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var ai = Controller(new CoreAi(client));
            var routing = ai.Current.Routing;
            Assert.True(routing.QuickPrefixEnabled);
            Assert.True(routing.QuickInlineMode);
            Assert.True(routing.ChatSendOnEnter);
            Assert.False(routing.ChatPinned);
            Assert.NotNull(ai.Current.ProviderOf(AiValues.CustomOpenAi));
            Assert.Equal(ai.ChatRoute(), ai.QuickRoute());
        }
    }

    [Fact]
    public void AChatIsExportedAndItsReadOnlyToolsAllowed()
    {
        using var scratch = new Scratch("ai-export");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var ai = Controller(new CoreAi(client));
            var chat = ai.CreateChat("Trip plan")!;
            var export = ai.ExportChat(chat.Id)!;
            Assert.StartsWith("# Trip plan", export.Markdown, StringComparison.Ordinal);
            Assert.True(ai.AllowReadOnlyTools(chat.Id, true));
            Assert.False(ai.AllowReadOnlyTools("no-such-chat", true));
            Assert.Null(ai.ExportChat("no-such-chat"));
        }
    }

    [Fact]
    public void TheCoreCleansAReplacement()
    {
        using var scratch = new Scratch("ai-clean");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var ai = Controller(new CoreAi(client));
            Assert.Equal("fixed", ai.CleanReplacement("```text\nfixed\n```"));
            Assert.Equal("quoted", ai.CleanReplacement("\"quoted\""));
        }
    }

    [Fact]
    public async Task AnAttachedFileIsReadByTheCore()
    {
        using var scratch = new Scratch("ai-attach");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var ai = Controller(new CoreAi(client));
            var path = Path.Combine(scratch.Path, "note.md");
            await File.WriteAllTextAsync(path, "hello", TestContext.Current.CancellationToken);
            var file = (await ai.ReadAttachmentFileAsync(path))!;
            Assert.Equal("note.md", file.Label);
            Assert.Equal("hello", file.Content);
            Assert.Equal("text/markdown", file.Mime);
            Assert.Null(await ai.ReadAttachmentFileAsync(Path.Combine(scratch.Path, "missing.txt")));
        }
    }

    [Fact]
    public async Task ADeadLocalServerTestsAsUnreachable()
    {
        using var scratch = new Scratch("ai-test-provider");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            client.SetSetting("ai.lmstudio_url", "\"http://127.0.0.1:9\"");
            var model = new AiPageModel(client);
            model.Reload();
            var result = (await model.TestProviderAsync("lmstudio"))!;
            Assert.False(result.Ok);
            Assert.Equal("network", result.ErrorKind);
            Assert.Equal("Unreachable", model.StatusLineOf(model.State.ProviderOf("lmstudio")!));
            Assert.False(model.IsBusy("lmstudio"));
        }
    }

    // The settings page.

    [Fact]
    public void ThePageWritesTheRoutesAndTheBehaviour()
    {
        using var scratch = new Scratch("ai-page-routing");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var model = new AiPageModel(client);
            model.Reload();
            Assert.Contains("ai_routing", AiPageModel.Sections);

            Assert.True(model.SetQuickRoute("openai", "gpt-4o-mini"));
            model.SetQuickInlineMode(false);
            model.SetQuickPrefixEnabled(false);
            model.SetChatSendOnEnter(false);
            model.SetChatPinned(true);
            model.SetMcpAllowReadonlySession(true);
            model.SetCopyFallback(true);
            Assert.Equal("openai", model.Routing.QuickProvider);
            Assert.Equal("gpt-4o-mini", model.Routing.QuickModel);
            Assert.False(model.Routing.QuickInlineMode);
            Assert.False(model.Routing.QuickPrefixEnabled);
            Assert.False(model.Routing.ChatSendOnEnter);
            Assert.True(model.Routing.ChatPinned);
            Assert.True(model.Routing.McpAllowReadonlySession);
            Assert.True(model.CopyFallback);

            Assert.True(model.SetQuickRoute("", "ignored"));
            Assert.Equal("", model.Routing.QuickModel);
            Assert.True(model.SetChatRoute("gemini", "gemini-pro"));
            Assert.Equal("gemini", model.State.DefaultProvider);
        }
    }

    [Fact]
    public void TheCustomEndpointTakesOnlyAnHttpsService()
    {
        using var scratch = new Scratch("ai-page-custom");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var model = new AiPageModel(client);
            model.Reload();
            Assert.False(model.SaveCustomOpenAi("Groq", "http://api.groq.com"));
            Assert.NotNull(model.ErrorOf("custom"));
            Assert.True(model.SaveCustomOpenAi("Groq", "https://api.groq.com/openai/v1/"));
            Assert.Null(model.ErrorOf("custom"));
            Assert.Equal("https://api.groq.com/openai/v1", model.Routing.CustomOpenAiUrl);
            Assert.Equal("Groq", model.CustomProvider!.Name);
            Assert.DoesNotContain(model.CloudProviders, p => p.Id == AiValues.CustomOpenAi);
        }
    }

    [Fact]
    public void TheProfileIsSavedAMomentAfterTypingStops()
    {
        using var scratch = new Scratch("ai-page-autosave");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var timers = new FakeTimers();
            var model = new AiPageModel(client, timers: timers);
            model.Reload();
            model.EditProfile("I write in Rust");
            model.EditProfile("I write in Rust and C#");
            Assert.Equal("", model.State.Profile);
            Assert.True(model.HasPendingDraft);
            Assert.Single(timers.Live);

            timers.FireAll();
            Assert.Equal("I write in Rust and C#", model.State.Profile);
            Assert.Equal("profile", model.SavedField);
            Assert.False(model.HasPendingDraft);

            model.EditSystemPrompt("Be brief");
            model.Dispose();
            var reopened = new AiPageModel(client);
            reopened.Reload();
            Assert.Equal("Be brief", reopened.State.SystemPrompt);
        }
    }

    [Fact]
    public void APresetKeepsItsRouteSlugAndOutputMode()
    {
        using var scratch = new Scratch("ai-page-presets");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var model = new AiPageModel(client);
            model.Reload();
            Assert.True(model.SaveCommand("", "Shorten", "Shorten: {selection}", "openai", "gpt-4o-mini", "", "/Short", "replace"));
            var saved = Assert.Single(model.CustomCommands);
            Assert.Equal("short", saved.Slug);
            Assert.Equal("replace", saved.OutputMode);
            Assert.Equal("openai", saved.Provider);

            Assert.False(model.SaveCommand("", "Other", "x {selection}", slug: "short"));
            Assert.Contains("/short", model.ErrorOf("commands"), StringComparison.Ordinal);
            Assert.False(model.SaveCommand("", "Clash", "x {selection}", slug: "fix"));

            Assert.Contains(model.Presets("/short"), c => c.Id == saved.Id);
            Assert.Contains(model.Presets("grammar"), c => c.IsBuiltin);
            Assert.False(model.CanBindHotkeys);
            Assert.EndsWith(":ai.quick_fix", model.PresetItemKey("builtin.fix_spelling"), StringComparison.Ordinal);
            Assert.NotNull(model.SetPresetHotkey(saved.Id, Flash.Kit.HotKey.Combo.Parse("Ctrl+Alt+K")!));
        }
    }

    [Fact]
    public void MemoriesAreSearchedAndTheHistoriesCleared()
    {
        using var scratch = new Scratch("ai-page-memory");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var model = new AiPageModel(client);
            model.Reload();
            Assert.True(model.AddMemory("I prefer metric units"));
            Assert.True(model.AddMemory("My name is Sam"));
            Assert.Single(model.MemoriesMatching("metric"));
            Assert.Equal(2, model.MemoriesMatching("").Count);

            var ai = Controller(new CoreAi(client));
            _ = ai.CreateChat("one");
            _ = ai.CreateChat("two");
            Assert.Equal(2, model.ClearChats());
            Assert.Empty(ai.Chats(includeArchived: true));
            Assert.True(model.ClearQuickHistory());
        }
    }

    // The Selection AI palette.

    [Fact]
    public void ThePaletteOrdersPresetsAndRemembersLanguages()
    {
        var commands = new List<AiCommand>
        {
            new() { Id = "cmd-1", Title = "Mine", IsBuiltin = false },
            new() { Id = "builtin.summarize", Title = "Summarize", IsBuiltin = true, Slug = "summarize" },
            new() { Id = "builtin.fix_spelling", Title = "Fix Spelling and Grammar", IsBuiltin = true, Slug = "fix" },
        };
        Assert.Equal(["builtin.fix_spelling", "builtin.summarize", "cmd-1"], AiSelectionPalette.Ordered(commands).Select(c => c.Id));

        const string List = """{"commands":[{"id":"cmd-1","title":"Mine","is_builtin":false},{"id":"builtin.summarize","title":"Summarize","is_builtin":true,"slug":"summarize"},{"id":"builtin.fix_spelling","title":"Fix Spelling and Grammar","is_builtin":true,"slug":"fix"}]}""";
        var core = new ScriptedAi
        {
            StreamJson = ScriptedAi.Stream(11, "streaming"),
            Answer = cmd => cmd.Contains("command_list", StringComparison.Ordinal) ? List : null,
        };
        var ai = Controller(core);
        var palette = new AiSelectionPalette(ai, "teh text\nhere", ["German"]);
        Assert.Equal("teh text here", palette.PreviewLine());
        Assert.Equal(3, palette.WordCount);
        Assert.Equal("builtin.fix_spelling", palette.Exact("/fix")!.Id);
        Assert.Single(palette.Filter("summ"));

        palette.RememberLanguage("Turkish");
        palette.RememberLanguage("german");
        Assert.Equal(["german", "Turkish"], palette.RecentLanguages);

        Assert.True(palette.RunPreset(palette.Presets[0]));
        Assert.Equal(11UL, palette.StreamId);
        Assert.Contains(core.Sent, s => s.Contains("\"command_id\":\"builtin.fix_spelling\"", StringComparison.Ordinal)
            && s.Contains("\"selection\":\"teh text\\nhere\"", StringComparison.Ordinal));
        Assert.True(palette.Retry());
        Assert.Contains(core.Sent, s => s.Contains("\"op\":\"cancel\"", StringComparison.Ordinal) && s.Contains("\"stream_id\":11", StringComparison.Ordinal));

        core.StreamJson = ScriptedAi.Stream(11, "done", "the text here");
        _ = ai.OnCoreChanged();
        Assert.True(palette.HasResult);
        Assert.Equal("teh text\nhere\n\nthe text here", palette.InsertedBelow());
    }
}
