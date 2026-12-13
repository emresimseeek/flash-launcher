using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Migrator;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// Milestone M8 (v0.3.0: 30-Second Full Migrator) hermetic real-core tests on Windows.
/// </summary>
public sealed class MigratorM8Tests
{
    private const string FullFiveCategoryArchiveJson = """
        {
          "snippets": [
            { "name": "Work Signature", "keyword": ";sig", "text": "Best regards,\nTeam", "tags": ["work"] },
            { "name": "Standup", "keyword": ";stand", "text": "Yesterday / Today / Blockers" }
          ],
          "quicklinks": [
            { "name": "Rust Docs", "link": "https://docs.rs/{query}", "tags": ["dev"] },
            { "name": "Issue Tracker", "link": "https://issues.example.com/search?q={query}", "preferExistingTab": true }
          ],
          "aliases": {
            "commands:system.lock": ["lk"],
            "commands:clipboard.history": ["cb"]
          },
          "hotkeys": {
            "commands:system.lock": "Ctrl+Shift+L",
            "commands:clipboard.history": "Ctrl+Alt+C"
          },
          "windowLayouts": [
            {
              "name": "Coding Desk",
              "others": "leave",
              "entries": [
                { "app": "com.example.Editor", "display": 0, "x": 0.0, "y": 0.0, "width": 0.5, "height": 1.0 },
                { "app": "com.example.Terminal", "display": 0, "x": 0.5, "y": 0.0, "width": 0.5, "height": 1.0 }
              ]
            }
          ]
        }
        """;

    private const string UpdatedFiveCategoryArchiveJson = """
        {
          "snippets": [
            { "name": "Work Signature", "keyword": ";sig", "text": "Updated signature body" }
          ],
          "quicklinks": [
            { "name": "Rust Docs", "link": "https://docs.rs/latest/{query}" }
          ],
          "aliases": {
            "commands:system.sleep": ["lk"]
          },
          "hotkeys": {
            "commands:system.sleep": "Ctrl+Shift+L"
          },
          "windowLayouts": [
            {
              "name": "Coding Desk",
              "others": "leave",
              "entries": [
                { "app": "com.example.UpdatedEditor", "display": 0, "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }
              ]
            }
          ]
        }
        """;

    private static (Flash.Core.Core Core, CoreClient Client) HermeticCore(Scratch scratch)
    {
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        return (core, new CoreClient(core));
    }

    [Fact]
    public void FormatsReturnsAllNeutralFormatsPoliciesCategoriesAndByteLimit()
    {
        using var scratch = new Scratch("migrator-formats");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var controller = new MigratorController(new CoreMigrator(client));
            var result = controller.LoadFormats();

            Assert.NotNull(result);
            Assert.True(result!.Ok);
            Assert.Equal(16 * 1024 * 1024, result.MaxFileBytes);
            Assert.Equal(result.MaxFileBytes, controller.MaxFileBytes);
            Assert.Equal(["skip", "overwrite", "keep_both"], result.ConflictPolicies);
            Assert.Equal(["snippets", "quicklinks", "aliases", "hotkeys", "window_layouts"], result.Categories);

            var ids = result.Formats.Select(f => f.Id).ToList();
            Assert.Contains("auto", ids);
            Assert.Contains("launcher_archive", ids);
            Assert.Contains("alfred_snippets", ids);
            Assert.Contains("quicklinks_json", ids);
            Assert.Contains("snippets_csv", ids);
            Assert.Contains("flash_export", ids);
            Assert.Equal(result.Formats.Count, controller.Formats.Count);
        }
    }

    [Fact]
    public void PreviewAndApplyMigrateAllFiveCategoriesIntoRealCore()
    {
        using var scratch = new Scratch("migrator-five-categories");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var lines = new List<string>();
            var controller = new MigratorController(new CoreMigrator(client), lines.Add);
            var req = new MigratorRequest
            {
                Format = "auto",
                Content = FullFiveCategoryArchiveJson,
                ConflictPolicy = "skip",
                Include = MigratorCategoryInclude.All(),
            };

            var baselineQuicklinks = client.Quicklinks().Count;

            var preview = controller.Preview(req);
            Assert.NotNull(preview);
            Assert.True(preview!.Ok);
            Assert.Equal("launcher_archive", preview.DetectedFormat);
            Assert.False(preview.NeedsPassphrase);
            Assert.Equal(2u, preview.Counts.Snippets);
            Assert.Equal(2u, preview.Counts.Quicklinks);
            Assert.Equal(2u, preview.Counts.Aliases);
            Assert.Equal(2u, preview.Counts.Hotkeys);
            Assert.Equal(1u, preview.Counts.WindowLayouts);
            Assert.Equal(9L, preview.Counts.Total);
            Assert.Equal(9u, preview.ActionableCounts.ImportNew);
            Assert.Empty(preview.Conflicts);

            // Preview must be strictly dry-run.
            Assert.Empty(client.GetSnippets());
            Assert.Equal(baselineQuicklinks, client.Quicklinks().Count);

            var applied = controller.Apply(req);
            Assert.NotNull(applied);
            Assert.True(applied!.Ok);
            Assert.Equal(2u, applied.Imported.Snippets);
            Assert.Equal(2u, applied.Imported.Quicklinks);
            Assert.Equal(2u, applied.Imported.Aliases);
            Assert.Equal(2u, applied.Imported.Hotkeys);
            Assert.Equal(1u, applied.Imported.WindowLayouts);
            Assert.Equal(0L, applied.Overwritten.Total);
            Assert.Equal(0L, applied.Skipped.Total);
            Assert.NotEmpty(lines);

            Assert.Equal(2, client.GetSnippets().Count);
            Assert.Equal(baselineQuicklinks + 2, client.Quicklinks().Count);
            Assert.Contains(client.Quicklinks(), q => q.Name == "Rust Docs");
            Assert.Contains(client.Quicklinks(), q => q.Name == "Issue Tracker");
            Assert.Contains(client.Aliases(), a => a.Alias == "lk" && a.ItemKey == "commands:system.lock");
            Assert.Contains(client.Hotkeys(), h => h.ItemKey == "commands:system.lock");
        }
    }

    [Fact]
    public void ConflictPoliciesSkipOverwriteAndKeepBothWorkAcrossAllFiveCategories()
    {
        // 1. Skip policy leaves existing items untouched.
        using (var scratch = new Scratch("migrator-policy-skip"))
        {
            var (core, client) = HermeticCore(scratch);
            using (core)
            {
                var controller = new MigratorController(new CoreMigrator(client));
                Assert.NotNull(controller.Apply(new MigratorRequest { Content = FullFiveCategoryArchiveJson, ConflictPolicy = "skip" }));

                var skipReq = new MigratorRequest { Content = UpdatedFiveCategoryArchiveJson, ConflictPolicy = "skip" };
                var preview = controller.Preview(skipReq);
                Assert.NotNull(preview);
                Assert.Equal(5, preview!.Conflicts.Count);
                Assert.All(preview.Conflicts, c => Assert.Equal("skip", c.Resolution));
                Assert.Equal(5u, preview.ActionableCounts.Skip);
                Assert.Equal(0L, preview.ActionableCounts.TotalMutations);

                var applied = controller.Apply(skipReq);
                Assert.NotNull(applied);
                Assert.Equal(5L, applied!.Skipped.Total);
                Assert.Equal(0L, applied.Imported.Total);
                Assert.Equal(0L, applied.Overwritten.Total);
                Assert.Contains(client.GetSnippets(), s => s.Keyword == ";sig" && s.Text == "Best regards,\nTeam");
                Assert.Contains(client.Quicklinks(), q => q.Name == "Rust Docs" && q.UrlTemplate == "https://docs.rs/{query}");
            }
        }

        // 2. Overwrite policy replaces existing items in place across all 5 categories.
        using (var scratch = new Scratch("migrator-policy-overwrite"))
        {
            var (core, client) = HermeticCore(scratch);
            using (core)
            {
                var controller = new MigratorController(new CoreMigrator(client));
                Assert.NotNull(controller.Apply(new MigratorRequest { Content = FullFiveCategoryArchiveJson, ConflictPolicy = "skip" }));

                var overwriteReq = new MigratorRequest { Content = UpdatedFiveCategoryArchiveJson, ConflictPolicy = "overwrite" };
                var preview = controller.Preview(overwriteReq);
                Assert.NotNull(preview);
                Assert.Equal(5, preview!.Conflicts.Count);
                Assert.All(preview.Conflicts, c => Assert.Equal("overwrite", c.Resolution));
                Assert.Equal(5u, preview.ActionableCounts.Overwrite);

                var applied = controller.Apply(overwriteReq);
                Assert.NotNull(applied);
                Assert.Equal(5L, applied!.Overwritten.Total);
                Assert.Equal(0L, applied.Skipped.Total);
                Assert.Contains(client.GetSnippets(), s => s.Keyword == ";sig" && s.Text == "Updated signature body");
                Assert.Contains(client.Quicklinks(), q => q.Name == "Rust Docs" && q.UrlTemplate == "https://docs.rs/latest/{query}");
                Assert.Contains(client.Aliases(), a => a.Alias == "lk" && a.ItemKey == "commands:system.sleep");
                Assert.Contains(client.Hotkeys(), h => h.ItemKey == "commands:system.sleep");
            }
        }

        // 3. Keep-both policy preserves existing items and imports disambiguated copies.
        using (var scratch = new Scratch("migrator-policy-keep-both"))
        {
            var (core, client) = HermeticCore(scratch);
            using (core)
            {
                var baselineQuicklinks = client.Quicklinks().Count;
                var controller = new MigratorController(new CoreMigrator(client));
                Assert.NotNull(controller.Apply(new MigratorRequest { Content = FullFiveCategoryArchiveJson, ConflictPolicy = "skip" }));

                var keepBothReq = new MigratorRequest { Content = UpdatedFiveCategoryArchiveJson, ConflictPolicy = "keep_both" };
                var preview = controller.Preview(keepBothReq);
                Assert.NotNull(preview);
                Assert.Equal(5, preview!.Conflicts.Count);
                Assert.True(preview.ActionableCounts.KeepBoth > 0);

                var applied = controller.Apply(keepBothReq);
                Assert.NotNull(applied);
                Assert.True(applied!.Imported.Snippets >= 1);
                Assert.True(applied.Imported.Quicklinks >= 1);
                Assert.Equal(3, client.GetSnippets().Count);
                Assert.Equal(baselineQuicklinks + 3, client.Quicklinks().Count);
                Assert.Contains(client.GetSnippets(), s => s.Text == "Best regards,\nTeam");
                Assert.Contains(client.GetSnippets(), s => s.Text == "Updated signature body");
            }
        }
    }

    [Fact]
    public void CategoryFilteringAndFilePathImportWork()
    {
        using var scratch = new Scratch("migrator-file-filter");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var baselineQuicklinks = client.Quicklinks().Count;
            var archivePath = Path.Combine(scratch.Path, "archive.json");
            File.WriteAllText(archivePath, FullFiveCategoryArchiveJson);

            var controller = new MigratorController(new CoreMigrator(client));
            var req = new MigratorRequest
            {
                Format = "launcher_archive",
                Path = archivePath,
                ConflictPolicy = "skip",
                Include = new MigratorCategoryInclude
                {
                    Snippets = true,
                    Quicklinks = false,
                    Aliases = false,
                    Hotkeys = false,
                    WindowLayouts = false,
                },
            };

            var preview = controller.Preview(req);
            Assert.NotNull(preview);
            Assert.Equal(2u, preview!.Counts.Snippets);
            Assert.Equal(0u, preview.Counts.Quicklinks);
            Assert.Equal(0u, preview.Counts.Aliases);
            Assert.Equal(0u, preview.Counts.Hotkeys);
            Assert.Equal(0u, preview.Counts.WindowLayouts);

            var applied = controller.Apply(req);
            Assert.NotNull(applied);
            Assert.Equal(2u, applied!.Imported.Snippets);
            Assert.Equal(2, client.GetSnippets().Count);
            Assert.Equal(baselineQuicklinks, client.Quicklinks().Count);
            Assert.Empty(client.Aliases());
            Assert.Empty(client.Hotkeys());
        }
    }

    [Fact]
    public void MigratorPageModelStateTransitionsAndRedactionWork()
    {
        using var scratch = new Scratch("migrator-page-model");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var snippetsWritten = 0;
            var prefetched = 0;
            var services = new SettingsServices
            {
                SnippetsWritten = () => snippetsWritten++,
                Prefetch = () => prefetched++,
            };
            using var model = new MigratorPageModel(client, services);
            var changes = 0;
            model.Changed += () => changes++;

            model.Reload();
            Assert.NotEmpty(model.Formats);
            Assert.Equal("auto", model.SelectedFormat);
            Assert.Equal("skip", model.ConflictPolicy);
            Assert.False(model.HasSource);
            Assert.False(model.CanPreview);
            Assert.False(model.CanApply);

            // Reject invalid conflict policy and unsupported format without mutating state.
            Assert.False(model.SetConflictPolicy("invalid_policy"));
            Assert.NotNull(model.ErrorOf(MigratorPageModel.ErrorKey));
            Assert.False(model.SetFormat("nonexistent_format"));
            Assert.NotNull(model.ErrorOf(MigratorPageModel.ErrorKey));

            // Preview without source reports error cleanly.
            Assert.Null(model.RunPreview());
            Assert.NotNull(model.ErrorOf(MigratorPageModel.ErrorKey));

            // Provide archive content + transient passphrase and verify strict ToString() redaction.
            var secretPass = "super-secret-passphrase-999";
            model.SetInlineContent(FullFiveCategoryArchiveJson);
            model.SetPassphrase(secretPass);
            Assert.True(model.CanPreview);
            Assert.False(model.CanApply);
            Assert.DoesNotContain(secretPass, model.ToString(), StringComparison.Ordinal);
            Assert.DoesNotContain("Work Signature", model.ToString(), StringComparison.Ordinal);

            // Preview computes counts and enables Apply.
            var preview = model.RunPreview();
            Assert.NotNull(preview);
            Assert.True(model.CanApply);
            Assert.Null(model.ErrorOf(MigratorPageModel.ErrorKey));
            Assert.DoesNotContain("Work Signature", preview!.ToString(), StringComparison.Ordinal);

            // Toggling a category while a preview is active automatically recomputes preview.
            model.SetIncludeWindowLayouts(false);
            Assert.NotNull(model.Preview);
            Assert.Equal(0u, model.Preview!.Counts.WindowLayouts);
            Assert.Equal(8L, model.Preview.Counts.Total);

            // Apply writes to core, clears passphrase, and notifies services.
            var applied = model.RunApply();
            Assert.NotNull(applied);
            Assert.True(applied!.Ok);
            Assert.Equal(8L, applied.Imported.Total);
            Assert.Equal("", model.Passphrase);
            Assert.Equal(1, snippetsWritten);
            Assert.Equal(1, prefetched);

            // Switching conflict policy on a re-preview updates conflict resolutions live.
            model.SetInlineContent(UpdatedFiveCategoryArchiveJson);
            var skipPreview = model.RunPreview();
            Assert.NotNull(skipPreview);
            Assert.Equal(4, skipPreview!.Conflicts.Count);
            Assert.False(model.CanApply);

            Assert.True(model.SetConflictPolicy("overwrite"));
            Assert.NotNull(model.Preview);
            Assert.All(model.Preview!.Conflicts, c => Assert.Equal("overwrite", c.Resolution));
            Assert.True(model.CanApply);

            // Reset restores defaults and clears state.
            model.Reset();
            Assert.False(model.HasSource);
            Assert.Null(model.Preview);
            Assert.Null(model.ApplyResult);
            Assert.Equal("skip", model.ConflictPolicy);
            Assert.True(model.IncludeWindowLayouts);
            Assert.True(changes > 0);
        }
    }

    [Fact]
    public void RequestAndModelsNeverLeakPathsOrPassphrasesInToString()
    {
        var req = new MigratorRequest
        {
            Format = "launcher_archive",
            Path = @"C:\Users\alice\Private\my-secret-export.json",
            Passphrase = "correct-horse-battery-staple",
            ConflictPolicy = "overwrite",
        };
        var text = req.ToString();
        Assert.DoesNotContain("alice", text, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("my-secret-export", text, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("correct-horse", text, StringComparison.OrdinalIgnoreCase);
        Assert.Contains("hasPath=True", text, StringComparison.Ordinal);
        Assert.Contains("hasPassphrase=True", text, StringComparison.Ordinal);

        var conflict = new MigratorConflict
        {
            Kind = "snippet",
            Key = ";secret-key",
            Existing = "old confidential text",
            Incoming = "new confidential text",
            Resolution = "overwrite",
        };
        Assert.DoesNotContain("secret-key", conflict.ToString(), StringComparison.Ordinal);
        Assert.DoesNotContain("confidential", conflict.ToString(), StringComparison.Ordinal);

        var sample = new MigratorSampleItem
        {
            Kind = "quicklink",
            Title = "Internal Wiki",
            Detail = "https://private.corp/secret",
            Status = "new",
        };
        Assert.DoesNotContain("Internal Wiki", sample.ToString(), StringComparison.Ordinal);
        Assert.DoesNotContain("private.corp", sample.ToString(), StringComparison.Ordinal);
    }

    [Fact]
    public void MigratorOpenCommandAndRowGlyphAreRegistered()
    {
        Assert.True(RowGlyphs.ByIconKey.TryGetValue("migrator.open", out var symbol), "missing RowGlyphs entry for migrator.open");
        Assert.False(string.IsNullOrWhiteSpace(symbol));
        Assert.NotEqual(RowGlyphs.CommandFallback, symbol);
        Assert.Contains(symbol, RowGlyphs.AllNames);
        Assert.Equal(symbol, RowGlyphs.For(RecordKinds.Command, "migrator.open"));

        using var scratch = new Scratch("migrator-command-list");
        var (core, client) = HermeticCore(scratch);
        using (core)
        {
            var commands = client.CommandList();
            Assert.Contains(commands, c => c.ItemKey == "commands:migrator.open");
        }

        // NoCoreClient refuses migrator calls cleanly.
        var noCore = new NoCoreClient();
        var ex = Assert.Throws<FlashException>(() => noCore.MigratorCommandJson(MigratorJson.FormatsCommand()));
        Assert.Equal(FlashErrorKind.Internal, ex.Kind);
    }
}
