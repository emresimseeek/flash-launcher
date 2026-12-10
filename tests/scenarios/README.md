# Scenarios

End-to-end scenarios of the core, played through the C bridge by three players:

- Rust: `core/flash-ffi/tests/scenarios.rs` (one test per area file, `FLASH_SCENARIO=<name>` plays
  one scenario, `FLASH_SCENARIO_DUMP=1` prints every block it receives);
- Swift: `apps/mac/FlashCore/Tests/FlashCoreTests/ScenarioTests.swift`;
- C#: `apps/windows/Flash.Bridge.Tests/ScenarioTests.cs`.

A scenario with a `fault` step tampers with files on disk and is played by Rust only; every other
scenario is played by all three. Nothing declares this: it follows from the steps.

## Files

One file per area, `{"format": 1, "area": "<name>", "scenarios": [...]}`. Scenario names are unique
across files, dotted lower snake_case (`calc.primary_copies`). The areas are `apps`, `home`, `actions`,
`ranking`, `calculator`, `commands` (also quicklinks, aliases and hotkeys), `shortcuts`, `clipboard`, `snippets`, `files`,
`settings`, `persistence`, `concurrency`, `shutdown`, `cancellation`, `misuse`, `faults`, `fallbacks`, `processes`, `audio` and `timers`; `home.json` covers the
home list, pins and hidden suggestions, `fallbacks.json` the section that ends a root list (`FlashConfig.flags`, `flash_block_sections`, `flash_fallback_list`, the seeded web searches), `actions.json` the per-row action lists (`row_actions`, `command_list`, `row_action_shortcuts`). `fixtures/` holds the app list the
`apps_sync` step can name (`apps-small`) and the negative fixtures every player must refuse.

A scenario object has `name`, `doc` (what it proves and the decision it comes from), `review`
(true until the owner has looked at it), an optional `tree` (files laid out under `${root}`:
`files`, `dirs`, `packages` with an `Info.plist`, `generate` for `d0000/f00000.txt` trees),
an optional `config_toml`, and `steps`.

Unknown fields, ops or enum names anywhere fail the load in every player, as do a wrong JSON type
and a duplicate key. So a typo is never a silent no-op.

## Values

- A string is UTF-8 text. `{"hex": "ff41"}` is a byte string that need not be UTF-8 (it makes the
  step raw in Swift and C#); `{"repeat": "a", "times": 10485761}` is a long text.
- Placeholders in every string: `${data}`, `${data_b}` (the data folders of cores `a` and `b`),
  `${root}` (the tree root), `${sep}`, `${rep}` (the repeat index inside `parallel`) and `$name`,
  a value bound earlier with `as`. An unknown one fails the step.
- Strings are compared by UTF-8 bytes in every player (never canonical equivalence).
- Status names: `ok`, `invalid_argument`, `not_found`, `permission_denied`, `database_busy`,
  `database_corrupt`, `io`, `config_invalid`, `cancelled`, `timeout`, `internal`,
  `database_too_new`. Action kinds: `none`, `open_app`, `open_file`, `open_url`, `copy_text`,
  `paste_text`, `system`, `show_list`, `paste_clip`, `paste_calc_result`, `reveal_file`,
  `flash_command`, `copy_clip`, `search_list` (its `arg` compared byte for byte: the list name, an
  LF, the text), `quit_process`, `force_quit_process`, `set_audio_device`, `timers_changed`.

## Steps

Every step has `op` and optionally `expect` (`status`, default `ok`), `as` (binds the result),
`core` (`a` or `b`) and `label` (inside `parallel`). The ops and what each takes:

| op | fields | expect |
|---|---|---|
| `start` | `decimal_separator`, `fallbacks`, `seed_web_searches`, `processes`, `audio_devices`, `timers` (bools, default false: the `FlashConfig.flags` bits; `restart` keeps them) | |
| `restart`, `free`, `mark`, `index_scan`, `ranking_clear` | | |
| `flush` | `timeout_ms` | `status_any` |
| `set_clock` | `plus_ms`, `plus_days` (never decreasing) | |
| `abi` | | `abi_version`, `build_version` |
| `write_file` | `path`, `text` or `hex` | |
| `mkdir`, `remove_path` | `path` | |
| `rename_path` | `from`, `to` | |
| `write_config` | `toml` | |
| `config_settle` | `toml`, `section` | |
| `config_file` | | `lines`, `no_lines`, `line_count`, `same_as` |
| `apps_sync` | `apps` or `fixture`; each app has `stable_id`, `name`, `launch`, and optionally `alt_names`, `icon_key`, `modified_ms` and `reveal_path` (the file its reveal entry shows; absent or empty means none, so the row lists no reveal entry and its alternate pick opens it) | |
| `apps_changed` | `added`, `removed` | |
| `copy` | `kind`, `text`, `html`, `rtf`, `png`, `paths`, `paths_times`, `source_app` | |
| `keys` | `text` | `last`, `others` |
| `key` | `kind`, `ch` | `decision` |
| `files_changed` | `changes`, `cursor` | `skipped` |
| `hotkey_fired` | `combo` | `action` |
| `search` | `text`, `scope`, `limit`, `offset`, `blocks`, `superseded` | `top`, `titles`, `contains`, `absent`, `count`, `rows`, `absent_kinds`, `first`, `sections` (`[results, files, fallbacks]` of the last block, read with `flash_block_sections`) |
| `activate` | `query`, `block` (`first`, `final`, `zero`, `past_last`), `row` or `title`, `pick` | `action`, `arg_as` |
| `setting_get` | `key` | `value` |
| `setting_set` | `key`, `value` | |
| `setting_describe` | `index` | `key`, `kind`, `default` |
| `quicklink_add` | `name`, `url_template` | `id_min` |
| `quicklink_update` | `id`, `name`, `url_template` | |
| `quicklink_remove` | `id` | |
| `quicklink_list` | | `names` |
| `alias_add` | `item_key`, `alias` | |
| `alias_remove` | `alias` | |
| `alias_list` | | `alias_pairs`, `count` |
| `hotkey_set` | `item_key`, `combo` | |
| `hotkey_remove` | `item_key` | |
| `hotkey_list` | | `hotkey_pairs` |
| `snippet_add` | `name`, `keyword`, `text` | `id_min` |
| `snippet_update` | `id`, `name`, `keyword`, `text` | |
| `snippet_remove` | `id` | |
| `snippet_list` | | `keywords`, `snippets`, `count` |
| `clip_get` | `id` | `kind`, `text`, `formats`, `has_image`, `has_html`, `has_rtf`, `source_app` |
| `clip_delete` | `id` | |
| `clip_clear` | `mode`, `before_plus_ms` | `removed` |
| `shortcuts_dangling` | | `aliases`, `hotkeys` |
| `home` | `suggestion_limit`, `whats_new`, `fill_rows` (sent with the 16-byte request and a 20-byte sections out; without it the 12-byte request and 16 bytes) | `sections` (`flash_rows`, `pinned`, `suggested`, and `commands` with `fill_rows`), `titles`, `count`; `as` binds the block for `activate` and `row_item_key` |
| `row_item_key` | `query`, `block` (`first`, `final`), `row` or `title` | `key`; `as` binds the key as text |
| `pin_set` | `item_key`, `position` (default: append) | |
| `pin_remove` | `item_key` | |
| `pin_list` | | `keys` |
| `row_actions` | `query`, `block` (`first`, `final`), `row` or `title` | `actions`: one `[kind, pick, key, modifiers, flags]` list per entry, in display order; titles and footers are per OS, so they are only checked to be present |
| `command_list` | | `keys` (item keys in table order), `count` |
| `fallback_list` | | `fallback_entries`: one `[item_key, hidden]` pair per entry, in list order (`entries` is the index count) |
| `fallback_edit` | `item_key`, `edit` (`move`, `remove` or `add`), `position` (a move's place in the shown list without the entry; default: append) | |
| `row_action_shortcuts` | | `shortcuts`: `[key, modifiers]` pairs the list must hold, in any order; combos are per OS, so they are only checked to be present and every entry to carry a modifier |
| `files_set_blocked` | `paths` (absolute, `${root}${sep}` spelled) | `status` |
| `index_set_priority` | `priority` (`normal` or `low`) | `status` |
| `suggestion_hide` | `item_key` | |
| `suggestion_unhide_all` | | |
| `item_disable` | `item_key` | |
| `item_enable` | `item_key` | |
| `disabled_list` | | `disabled_entries`: `[item_key, missing]` pairs in config order |
| `root_sources` | | `sources`: `[name, title, off]` triples in registry order |
| `query_history` | | `texts`: recent root queries, newest first |
| `link_parse` | `url` | `kind` (`item`, `search`), `scope` (`root`, `files`), `text`, `item_key` |
| `link_item_block` | `item_key`, optional `text` | `titles`, `count`, `rows`; binds the block for `activate` and `row_item_key` |
| `link_for` | `item_key` | `link` |
| `ranking_forget` | `item_key` | |
| `index_roots` | | `roots`: one `[path, state]` pair per root, in config order; states are `unread`, `read`, `unreachable`, `missing`, `blocked`, `expired` (no bridge scenario can reach the last one or `unreachable`, but every player maps all six) |
| `index_status` | | `state`, `state_any`, `entries`, `entries_min`, `flags` (`stale`, `discarded`, `truncated`, `unreachable`; the same names in `wait_event` matches), `cursor`, `skipped_total`, `skipped_min` |
| `processes_set` | `processes` (each: `pid`, `name`, `memory_bytes`, optional `bundle_id`, `path`, `ports`) | |
| `open_windows_set` | `records` (each: `[token, title, app_name, icon_key, flags]`) | |
| `snippet_render` | `text`, `utc_offset_s`, `words` (`builtin` or fixture file name), `unrecorded` | `text`, `cursor_at`, `mode` (`type`, `paste`) |
| `menu_items_set` | `icon_key`, `records` (each: `[token, title, parent, shortcut, flags]`; `parent` is `null` for top-level menus) | |
| `lookup_answer` | `kind` (`translate`, `define`), `status`, `source`, `result`, `term`, `from_name`, `to_name` | |
| `lookup_clear` | | |
| `audio_devices_set` | `devices` (each: `id`, `name`, `transport`, `is_output`, `is_input`, `is_default_output`, `is_default_input`) | |
| `timer_list` | | `timers` (each: `id`, `kind`, `state`, `label`, `remaining_ms`, `phase`), `count` |
| `timer_edit` | `op` (`start`, `pause`, `resume`, `cancel`, `stop_all`), `id`, `kind`, `duration_ms`, `label`, `flags` | `id_min` |
| `clip_mirror_cap` | `items` | |
| `text_input_set` | `text`, `source` (`selection`, `clipboard_history`), `turkish`, `not_editable` | |
| `locale_set` | `time_zone`, `hour_cycle` (`0`, `12`, `24`) | |
| `calc_history_delete` | `item_key` | |
| `calc_history_clear` | | `removed` |
| `text_input_clear` | | |
| `wait_event` | `kind`, `match`, `timeout_ms` | |
| `expect_order` | `events` | |
| `expect_no_event` | `kind`, `match` | |
| `expect_events` | `kind`, `count`, `match` | |
| `parallel` | `threads`, `repeat` | `all_ok`, `ok_total`, `allowed_statuses`, `final_block_is_newest` |
| `on_next_event` | `kind`, `calls`, `then_free` | |
| `wait_hook` | | `statuses` |
| `misuse` | `case` | |
| `fault` (Rust only) | `kind`, `sql`, `path`, `from`, `to`, `mode`, `rows`, `text` | `exists`, `missing`, `matching_files`, `rows_on_disk`, `unchanged` |

`parallel` threads may run `search`, `keys`, `key`, `copy`, `setting_get`, `setting_set`,
`shortcuts_dangling`, `index_status`, `flush`, `snippet_add`, `alias_add`, `apps_sync`,
`apps_changed`, `files_changed`, `index_scan` and `activate`; `key` and `keys` on one thread only.
A hook (`on_next_event`) may call `search`, `activate`, `setting_get`, `setting_set`, `flush`, `key`,
`shortcuts_dangling`, `index_status`, `index_scan`, `clip_get` and `poll_search_until_cancelled`.

## Player rules

- **Blocks.** `blocks` is how many result blocks the query delivers (1, or 2 when a slow phase
  runs). The player waits for exactly that many, 10 s each, and fails on a further block of that
  query before the next search. `superseded: true` is the one outcome set for a query replaced at
  once: whatever it delivered arrived before the newer query's first block, never after it.
  Every player stamps each block with its arrival number to check this.
- **No sleeps.** Every wait is on an event, a flush or a hook result, with a timeout; a scenario
  has 60 s in all.
- **Events.** Every event is recorded in order. `wait_event` claims the first unclaimed match
  since the last `mark`; `expect_order` proves order between bound events.
- **The barrier.** `expect_no_event` and `expect_events` first flush and then wait for the block of
  a two-character root search: every notice posted before has fired by then.
- **Config writes need a settle.** After a hand edit of config.toml (`write_config`, or a disk op on
  the file), a no-event check of settings, error or dangling events needs a `wait_event` or a
  `config_settle` first; the loader refuses the scenario otherwise. API writes need only the
  barrier.
- **Roots.** Every scenario's `[files] roots` stays inside its scratch folder: the player appends
  `roots = ["${root}"]` to any TOML text without a `[files]` table, and every scan or file batch
  fails unless every root lies in the scratch folder.
- **Raw cores.** A scenario with `on_next_event`, and the two "no callback after free" scenarios,
  run on a raw core in Swift and C# with the player's own C callback.
- **Checks on every call.** Every out-string is UTF-8; block layout 2 and list layout 1; every text
  ref and highlight range lies inside its block and title; `*out_err` is set with a matching kind
  after every failed raw call and NULL after a successful one (all three players); and (Rust)
  every out holds its documented failure value after a failed call (0xAA prefill), and the player
  frees every allocation it is handed exactly once. That count catches the player's own leaks and
  double frees, not a library leak of something it never hands out.
- **Clean up.** Each scenario runs in its own scratch folder, removed at the end, pass or fail.

## Editing

Scenarios are never edited to make code pass. A new scenario carries `review: true` until the owner
has looked at it; an expected value changes only by owner decision.
