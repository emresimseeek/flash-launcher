# Two tiers: `just fast` while editing (changed crates and their dependents only) and
# `just check`, the full gate, once per milestone (the pre-push hook runs it; a push is a milestone).
# Cargo recipes run inside core/, where the workspace and the `cargo xtask` alias live.

set shell := ["bash", "-euo", "pipefail", "-c"]

xcframework_dir := "apps/mac/FlashCore/Artifacts/CFlash.xcframework"

# The .NET SDK; a machine whose `dotnet` on PATH is a runtime only (or an older SDK) points
# FLASH_DOTNET at the SDK's dotnet executable.
dotnet := env_var_or_default("FLASH_DOTNET", "dotnet")

# Node.js 24.12 or newer for the plugin SDK checks and the plugin process tests, resolved once to an
# absolute path (a relative one would let a test fall back to discovery); empty when not found, and
# every recipe that needs it then fails at once. On Windows Git Bash the path is turned into a
# Windows path, which a Rust Command can start.
export FLASH_NODE := `n="${FLASH_NODE:-node}"; p="$(command -v "$n" 2>/dev/null || true)"; case "$p" in "") ;; /*) ;; *) p="$(cd "$(dirname "$p")" && pwd)/$(basename "$p")" ;; esac; case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) [ -n "$p" ] && p="$(cygpath -w "$p")" ;; esac; printf '%s' "$p"`

# Where cargo puts its build output, as an absolute path. Same rule as cargo and xtask: an explicit
# CARGO_TARGET_DIR wins (relative to core/, where cargo runs), so the Swift and C# gates link the
# library cargo just built instead of an older one left in core/target.
cargo_target := `t="${CARGO_TARGET_DIR:-target}"; case "$t" in /*) echo "$t" ;; *) echo "$(pwd)/core/$t" ;; esac`

# The C# tests load the release library built for this machine. Naming the target explicitly puts
# it where the XCFramework build puts its own on a Mac, so the Swift and C# gates share one fat-LTO
# build instead of compiling flash-ffi twice.
host_target := `rustc -vV | sed -n 's/^host: //p'`

# The mkdir lock every heavy job (release builds, the app publish, benches) takes, one at a time.
bench_lock := env_var_or_default("FLASH_BENCH_LOCK", home_directory() / "Desktop" / "flash-bench.lock")

# Every budgeted bench in one cargo invocation: flash-core (18 modules) and flash-search (2 modules)
# each link once via their `all` harness instead of once per file, cutting fat-LTO link count from
# 24 binaries to 6 with identical codegen and identical Criterion benchmark IDs.
bench_targets := "-p flash-core --bench all -p flash-search --bench all -p flash-store --bench store -p flash-index --bench index -p flash-plugin-protocol --bench protocol -p flash-http --bench http_policy"

# The flags of the other cargo builds the gate runs, each in one place: the recipes build with them,
# and after a green gate `_sweep-units` asks cargo about exactly these builds to learn which unit
# folders they use.
lint_args := "--locked --workspace --all-targets --all-features"
test_args := "--locked --workspace --all-features"
windows_check_args := "--locked --target x86_64-pc-windows-msvc -p flash-search -p flash-index -p flash-types -p flash-plugin-protocol -p flash-plugin-check -p flash-plugin-capabilities -p flash-plugin-scaffold -p flash-shell"
wasm_check_args := "--locked --target wasm32-unknown-unknown -p flash-types"
xcframework_ffi_args := "--locked --release -p flash-ffi --target aarch64-apple-darwin"
mac_helpers_args := "--locked --release --target aarch64-apple-darwin -p flash-cli -p flash-box"
ffi_release_args := "--locked --release -p flash-ffi --target " + host_target
win_helpers_args := "--locked --release --target " + host_target + " -p flash-cli -p flash-box -p flash-shell"
linux_helpers_args := "--locked --release -p flash-cli -p flash-box"

# Tests named `heavy_*` wait for `just check`; `cargo xtask affected` picks the crates.
# The edit loop: format, then lint the changed crates and test them and their dependents; then the
# Swift logic tests when apps/mac changed (`cargo xtask affected --mac`).
[working-directory: 'core']
fast:
    #!/usr/bin/env bash
    set -euo pipefail
    started=$SECONDS
    cargo fmt --all
    cargo xtask docrefs --changed
    # Milliseconds, so it runs on every pass instead of being scoped.
    cargo xtask tokens --check
    cargo xtask ui-values
    cargo xtask guards
    scope="$(cargo xtask affected)"
    mac="$(cargo xtask affected --mac)"
    win="$(cargo xtask affected --windows)"
    linux="$(cargo xtask affected --linux)"
    sdk="$(cargo xtask affected --sdk)"
    case "$scope" in
        none)
            echo "just fast: no Rust changes, so no clippy and no Rust tests"
            ;;
        *)
            if [ "$scope" = all ]; then
                lint_scope=(--workspace)
                filter="not group(=heavy) & not group(=node)"
            else
                lint_scope=()
                picks=""
                for crate in $scope; do
                    lint_scope+=(-p "$crate")
                    picks="${picks:+$picks | }rdeps(=$crate)"
                done
                filter="($picks) & not group(=heavy) & not group(=node)"
            fi
            cargo clippy --locked "${lint_scope[@]}" --all-targets --all-features -- -D warnings
            # Same cargo flags as `just test`, so both reuse one set of test builds. A stub crate with no
            # tests is not a failure here.
            cargo nextest run {{test_args}} --no-tests=warn -E "$filter"
            ;;
    esac
    # Milliseconds for the protocol files and a few seconds for tsc and the runner tests.
    if [ "$sdk" = sdk ]; then
        cargo xtask protocol --check
        "{{just_executable()}}" --justfile "{{justfile()}}" sdk-check
    fi
    echo "just fast: mac scope $mac"
    if [ "$mac" != none ]; then
        cd ..
        # The app links the XCFramework: build it when it is missing or the core under it changed.
        # A fat-LTO release build is a heavy job, so it runs only inside the shared lock: this Mac
        # panicked under two at once.
        stale=no
        [ -d "{{xcframework_dir}}" ] || stale=yes
        for crate in $scope; do
            case "$crate" in all | flash-ffi | flash-core | flash-search | flash-store | flash-index | flash-plugin-host | flash-plugin-protocol) stale=yes ;; esac
        done
        if [ "$stale" = yes ]; then
            lock="{{bench_lock}}"
            if ! mkdir "$lock" 2>/dev/null; then
                echo "just fast: XCFramework is stale and another heavy job holds the lock; rerun later or run 'just xcframework' yourself" >&2
                exit 1
            fi
            trap 'rmdir "$lock"' EXIT
            echo "just fast: building the XCFramework first (about 15-30 s warm, 1 s when nothing changed)"
            "{{just_executable()}}" --justfile "{{justfile()}}" xcframework
            rmdir "$lock"
            trap - EXIT
        fi
        # The whole wrapper suite takes about 13 s warm, so its scenario cases
        # run here too instead of being skipped.
        # The plugin-process tests (real Node) run in `just check` only, like the Rust `node` group.
        if [ "$mac" = wrapper ]; then
            swift test --package-path apps/mac/FlashCore --skip NodePluginTests
        fi
        swift test --package-path apps/mac/Flash --skip FlashUITests
    fi
    echo "just fast: windows scope $win"
    if [ "$win" != none ]; then
        if [ "{{os()}}" != windows ]; then
            echo "just fast: windows scope $win: skipped on {{os()}}"
        else
            cd "{{justfile_directory()}}"
            # The app tests load the release library: it is built when missing or when the core under
            # it changed, inside the shared lock, since a release build is a heavy job.
            stale=no
            [ -f "{{cargo_target}}/{{host_target}}/release/flash_ffi.dll" ] || stale=yes
            for crate in $scope; do
                case "$crate" in all | flash-ffi | flash-core | flash-search | flash-store | flash-index | flash-plugin-host | flash-plugin-protocol) stale=yes ;; esac
            done
            if [ "$stale" = yes ]; then
                if ! mkdir "{{bench_lock}}" 2>/dev/null; then
                    echo "just fast: flash_ffi.dll is stale and another heavy job holds the lock; rerun later or run 'just win-ffi' yourself" >&2
                    exit 1
                fi
                trap 'rmdir "{{bench_lock}}"' EXIT
                "{{just_executable()}}" --justfile "{{justfile()}}" win-ffi
                rmdir "{{bench_lock}}"
                trap - EXIT
            fi
            cd apps/windows
            # The plugin-process tests (real Node) run in `just check` only, like the Rust `node` group.
            if [ "$win" = wrapper ]; then
                "{{dotnet}}" test --project Flash.Bridge.Tests -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/" -- --filter-not-class Flash.Bridge.Tests.NodePluginTests
            fi
            "{{dotnet}}" test --project Flash.Kit.Tests -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/"
            "{{dotnet}}" build-server shutdown >/dev/null
        fi
    fi
    echo "just fast: linux scope $linux"
    if [ "$linux" != none ] || { [ "{{os()}}" = linux ] && [ "$scope" != none ]; }; then
        if [ "{{os()}}" != linux ]; then
            echo "just fast: linux scope $linux: skipped on {{os()}}"
        else
            "{{just_executable()}}" --justfile "{{justfile()}}" linux-lint
            "{{just_executable()}}" --justfile "{{justfile()}}" linux-test
        fi
    fi
    echo "just fast: passed (rust: $scope; sdk: $sdk; mac: $mac; windows: $win; linux: $linux) in $((SECONDS - started)) s"


# The state is taken before and after the gates: a tree edited while they ran is not the tree
# that passed. A green run on a clean tree stamps that tree's id, so the pre-push hook skips it,
# and then sweeps the build output in core/target that the gate neither used nor wrote.
# The full gate, once per milestone.
check:
    #!/usr/bin/env bash
    set -euo pipefail
    j=("{{just_executable()}}" --justfile "{{justfile()}}")
    started="$(date +%s)"
    before="$("${j[@]}" _content-tree)"
    FLASH_CHECK_TREE="$before" "${j[@]}" _gate
    after="$("${j[@]}" _content-tree)"
    stamp="$(git rev-parse --path-format=absolute --git-path flash-check-pass)"
    if [ "$before" != "$after" ]; then
        echo "just check: all gates passed; files changed while it ran, so nothing is stamped or swept"
        exit 0
    fi
    printf '%s\n' "$after" >"$stamp"
    echo "just check: all gates passed; stamped tree $after"
    profile="full"
    [ ! -f "{{cargo_target}}/gate-logs/profile" ] || profile="$(cat "{{cargo_target}}/gate-logs/profile")"
    if [ "$profile" = full ]; then
        # Now, while the tree is exactly what the gate built, so cargo can say what the gate used. A
        # failed sweep is reported and leaves the green result standing.
        if ! "${j[@]}" _sweep-units | (cd core && cargo xtask sweep --after-check "$started"); then
            echo "just check: the sweep failed (above); the gates passed and the stamp stands" >&2
        fi
    else
        echo "just check: narrow profile ($profile); skipping target sweep to preserve cached full-gate units"
    fi

# Releases and the pre-push hook for a tag use it, so no release rests on a reused suite run.
# The release gate: `just check` with the real-app suite and strict signing enforced.
release-check:
    FLASH_FORCE_UI=1 FLASH_RELEASE_CHECK=1 "{{just_executable()}}" --justfile "{{justfile()}}" check

# The tree id of the working files as they are (tracked edits and new, not ignored files), taken
# through a scratch index so the real index is untouched. A commit of exactly this content has the
# same tree id, so an agent's green run on uncommitted work spares the push a second run.
_content-tree:
    #!/usr/bin/env bash
    set -euo pipefail
    idx="$(git rev-parse --path-format=absolute --git-path flash-check-index)"
    cp "$(git rev-parse --path-format=absolute --git-path index)" "$idx"
    GIT_INDEX_FILE="$idx" git add -A >/dev/null
    GIT_INDEX_FILE="$idx" git write-tree
    rm -f "$idx"

# Every gate; the first failure stops the run. Cheap gates and the known flaky ones go first, so a
# red gate fails in minutes: the light gates that need no screen run side by side, each into its
# own log in gate-logs/ of the cargo target folder; then the heavier ones one by one, their output
# on the terminal; then, alone and last, the gates that take over the screen or measure time (the
# real-app suite and the benches). The shared gates run on every machine; the platform gates are
# the ones only the machine's own OS can run, so a Mac guards the Mac app and the Windows PC the
# Windows app, and each push is checked where it was made. Each gate runs in its own `just`, and a
# gate whose dependencies an earlier gate built runs with --no-deps, so the XCFramework and the
# Windows package are still built once per run. FLASH_CHECK_TREE is the tree `check` took first.
_gate:
    #!/usr/bin/env bash
    set -euo pipefail
    j=("{{just_executable()}}" --justfile "{{justfile()}}")
    os="{{os()}}"
    tree="${FLASH_CHECK_TREE:-$("${j[@]}" _content-tree)}"
    logs="{{cargo_target}}/gate-logs"
    rm -rf "$logs"
    mkdir -p "$logs"
    total=$SECONDS
    rows=()
    row() { rows+=("$(printf '%-22s %5s  %s' "$1" "$2" "$3")"); }
    summary() {
        printf '%-22s %5s  %s\n' gate wall result
        printf '%s\n' "${rows[@]}"
        printf '%-22s %4ds\n' total "$((SECONDS - total))"
    }
    gate() {
        local name="${*: -1}" started=$SECONDS
        if "${j[@]}" "$@"; then
            row "$name" "$((SECONDS - started))s" ok
            return
        fi
        row "$name" "$((SECONDS - started))s" FAILED
        summary
        echo "just check: gate $name failed" >&2
        exit 1
    }
    # Each side-by-side gate runs in its own process group, so an interrupted run stops all of them.
    side=()
    stop_side() { for pid in ${side[@]+"${side[@]}"}; do kill -TERM -- "-$pid" 2>/dev/null || true; done; }
    trap stop_side EXIT
    trap 'stop_side; exit 130' INT TERM
    side_by_side() {
        local name rc secs failed=()
        echo "just check: side by side, each logged to $logs/<gate>.log: $*"
        set -m
        for name in "$@"; do
            (
                started=$SECONDS
                rc=0
                "${j[@]}" "$name" >"$logs/$name.log" 2>&1 || rc=$?
                echo "$rc $((SECONDS - started))" >"$logs/$name.result"
            ) &
            side+=("$!")
        done
        set +m
        for pid in "${side[@]}"; do wait "$pid" || true; done
        side=()
        for name in "$@"; do
            rc=1 secs=0
            [ ! -f "$logs/$name.result" ] || read -r rc secs <"$logs/$name.result"
            if [ "$rc" = 0 ]; then
                row "$name" "${secs}s" "ok, side by side"
            else
                row "$name" "${secs}s" "FAILED, side by side"
                failed+=("$name")
            fi
        done
        [ "${#failed[@]}" -gt 0 ] || return 0
        for name in "${failed[@]}"; do
            echo "--- $name failed; the end of $logs/$name.log:" >&2
            tail -n 60 "$logs/$name.log" >&2
        done
        summary
        echo "just check: ${failed[*]} failed" >&2
        exit 1
    }
    # The real-app suite, stamped when it passes on an unchanged tree. On a Mac, default `just check`
    # relies on the fast headless `mac-test` suite (including real-Core `HeadlessUIFlowTests`) so it
    # never takes over the screen, keyboard or mouse; `FLASH_FORCE_UI=os` runs the lean OS-hook suite
    # (`mac-ui-os`), and `FLASH_FORCE_UI=1` / `just release-check` runs the full `mac-ui-test` suite.
    real_app() {
        local suite=$1 verdict
        if [ "$suite" = mac-ui-test ]; then
            if [ "${FLASH_FORCE_UI:-}" = os ]; then
                suite=mac-ui-os
                echo "$suite: runs because FLASH_FORCE_UI=os"
            else
                verdict="$(cd core && cargo xtask ui-suite "$tree")"
                case "$verdict" in
                    "skip "*)
                        echo "$suite: skipped: ${verdict#skip }"
                        row "$suite" 0s "skipped, headless mac-test covers UI flows"
                        return
                        ;;
                    "run "*) echo "$suite: runs ${verdict#run }" ;;
                    *) echo "just check: cargo xtask ui-suite printed '$verdict'" >&2; exit 1 ;;
                esac
            fi
        elif [ "$suite" = win-ui-test ]; then
            if [ "${FLASH_FORCE_UI:-}" = os ]; then
                suite=win-ui-os
                echo "$suite: runs because FLASH_FORCE_UI=os"
            elif [ "${FLASH_FORCE_UI:-}" != 1 ]; then
                echo "$suite: skipped: headless win-test covers UI flows; FLASH_FORCE_UI=os runs win-ui-os, FLASH_FORCE_UI=1 runs full suite"
                row "$suite" 0s "skipped, headless win-test covers UI flows"
                return
            fi
        fi
        gate --no-deps "$suite"
        if [ "$("${j[@]}" _content-tree)" = "$tree" ]; then
            (cd core && cargo xtask ui-suite --pass "$tree")
        else
            echo "$suite: files changed while it ran, so its stamp stays as it was"
        fi
    }
    if [ "$os" = windows ]; then
        # The working switches that run part of the suite fail the gate before anything is built.
        gate _win-no-working-switches
    fi
    # Built once first, so the side-by-side gates that run it do not queue behind its compile.
    gate _xtask-build
    gate_verdict="$(cd core && cargo xtask gate-scope)"
    gate_profile="${gate_verdict%% *}"
    gate_reason="${gate_verdict#* }"
    printf '%s\n' "$gate_profile" >"$logs/profile"
    echo "just check: profile=$gate_profile ($gate_reason)"
    mac_swift_cfg=release
    if [ "${FLASH_RELEASE_CHECK:-}" != 1 ] && [ "${FLASH_FULL_GATE:-}" != 1 ] && [ -z "${FLASH_FORCE_UI:-}" ]; then
        mac_swift_cfg=debug
    fi
    case "$gate_profile" in
        plugins-sdk)
            side_by_side fmt-check docrefs guards protocol-check sdk-check
            gate _test-plugins-sdk
            row "platform-gates" 0s "skipped, profile=plugins-sdk"
            ;;
        mac-only)
            if [ "$os" = macos ]; then
                side_by_side docrefs ui-values guards swift-format-check
                lib="{{cargo_target}}/aarch64-apple-darwin/release/libflash_ffi.a"
                xcf_stamp="{{cargo_target}}/xcframework.sha256"
                if [ -f "{{xcframework_dir}}/Info.plist" ] \
                    && [ -f "{{xcframework_dir}}/macos-arm64/libflash_ffi.a" ] \
                    && [ -f "$lib" ] \
                    && [ -f "$xcf_stamp" ] \
                    && [ "$(cat "$xcf_stamp")" = "$(shasum -a 256 "$lib" core/flash-ffi/include/flash.h apps/mac/FlashCore/module/module.modulemap)" ]; then
                    row "xcframework" 0s "skipped, up to date (profile=mac-only)"
                else
                    gate xcframework
                fi
                gate --no-deps swift-test
                gate --no-deps mac-test
                export FLASH_MAC_SWIFT_CONFIG="$mac_swift_cfg"
                gate --no-deps mac-app
                unset FLASH_MAC_SWIFT_CONFIG
                real_app mac-ui-test
            else
                side_by_side docrefs ui-values guards
                row "platform-gates" 0s "skipped, profile=mac-only on $os"
            fi
            ;;
        windows-only)
            side_by_side docrefs guards dotnet-format-check
            if [ "$os" = windows ]; then
                gate win-format-check
                if [ -f "{{cargo_target}}/{{host_target}}/release/flash_ffi.dll" ]; then
                    gate --no-deps win-test
                else
                    gate win-test
                fi
                gate dotnet-test
                gate win-app
                real_app win-ui-test
            else
                gate dotnet-test
                row "platform-gates" 0s "skipped, profile=windows-only on $os"
            fi
            ;;
        linux-only)
            side_by_side docrefs guards
            if [ "$os" = linux ]; then
                gate linux-lint
                gate linux-test
                gate linux-app
                row "mac-gates" 0s "skipped on linux (requires macOS / xcodebuild)"
                row "windows-ui-gates" 0s "skipped on linux (requires Windows / WinUI 3 .NET UI)"
            else
                row "platform-gates" 0s "skipped, profile=linux-only on $os"
            fi
            ;;
        full)
            light=(fmt-check docrefs tokens-check places-check ui-values guards header-check bindings-check abi-freeze-check deny windows-check wasm-check protocol-check sdk-check dotnet-format-check)
            if [ "$os" = macos ]; then
                light+=(swift-format-check)
            fi
            side_by_side "${light[@]}"
            # It reads cargo's output, so no other cargo runs beside it that could print a lock wait into it.
            gate release-deps-check
            gate lint
            gate test
            case "$os" in
                macos)
                    gate xcframework
                    gate --no-deps swift-test
                    gate --no-deps mac-test
                    ;;
                windows)
                    gate win-format-check
                    gate win-test
                    ;;
                linux)
                    gate linux-lint
                    gate linux-test
                    ;;
            esac
            gate dotnet-test
            case "$os" in
                macos)
                    export FLASH_MAC_SWIFT_CONFIG="$mac_swift_cfg"
                    gate --no-deps mac-app
                    unset FLASH_MAC_SWIFT_CONFIG
                    real_app mac-ui-test
                    ;;
                windows)
                    gate win-app
                    real_app win-ui-test
                    ;;
                linux)
                    gate linux-app
                    echo "platform gate (linux): skipped macOS xcodebuild and Windows .NET UI gates"
                    row "mac-gates" 0s "skipped on linux (requires macOS / xcodebuild)"
                    row "windows-ui-gates" 0s "skipped on linux (requires Windows / WinUI 3 .NET UI)"
                    ;;
                *) echo "platform gate ($os): no app is built here; shared gates only" ;;
            esac
            ;;
        *)
            echo "just check: unexpected gate-scope profile '$gate_profile'" >&2
            exit 1
            ;;
    esac
    if [ "${FLASH_RELEASE_CHECK:-}" = 1 ] || [ "${FLASH_RUN_BENCH:-}" = 1 ]; then
        gate bench
    else
        row "bench" 0s "skipped, runs in release-check / FLASH_RUN_BENCH=1"
    fi
    summary

# Scoped lint and tests for plugins/ and sdk/ PRs (skips unrelated core/app suites).
[working-directory: 'core']
_test-plugins-sdk:
    cargo clippy --locked -p flash-plugin-protocol -p flash-plugin-host -p flash-plugin-check -p flash-plugin-scaffold -p flash-cli -p flash-box --all-targets --all-features -- -D warnings
    cargo nextest run --locked -p flash-plugin-protocol -p flash-plugin-host -p flash-plugin-check -p flash-plugin-scaffold -p flash-cli -p flash-box --all-features -E 'not group(=heavy)'

# Built once at the start of the gate.
[working-directory: 'core']
_xtask-build:
    cargo build -q -p xtask

# The cargo messages of every build the gate runs, asked again once the gate has built them, so
# nothing compiles and every unit reports itself fresh: the sweep keeps the unit folders they name.
# The same flags as the gates', from the variables at the top.
[working-directory: 'core']
_sweep-units:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -q -p xtask --message-format=json
    cargo clippy -q {{lint_args}} --message-format=json -- -D warnings
    cargo test -q --no-run {{test_args}} --message-format=json
    cargo check -q {{windows_check_args}} --message-format=json
    cargo check -q {{wasm_check_args}} --message-format=json
    cargo build -q {{ffi_release_args}} --message-format=json
    if [ "{{os()}}" = macos ]; then
        cargo build -q {{xcframework_ffi_args}} --message-format=json
        cargo build -q {{mac_helpers_args}} --message-format=json
    elif [ "{{os()}}" = windows ]; then
        cargo build -q {{win_helpers_args}} --message-format=json
    fi
    if [ "${FLASH_RELEASE_CHECK:-}" = 1 ] || [ "${FLASH_RUN_BENCH:-}" = 1 ]; then
        cargo bench -q --locked {{bench_targets}} --no-run --message-format=json
    fi
    # The sweep refuses a list without this last line: a list cut short would leave out units.
    echo '{"reason":"flash-sweep-complete"}'

# Deletes the workspace crates' unit folders, incremental folders and static library copies in
# core/target that the last green check neither used nor wrote; `just check` does this itself.
# Applies the last green check's sweep again.
[working-directory: 'core']
sweep:
    cargo xtask sweep

[working-directory: 'core']
fmt-check:
    cargo fmt --all -- --check

# Comments, test names and log lines carry their reason themselves: docs/ is never pushed, so a
# pointer into it (a decision number, a section sign, a planning file name) leaves the reader of
# the code with nothing. `just fast` runs the same scan over the changed files only.
[working-directory: 'core']
docrefs:
    cargo xtask docrefs

[working-directory: 'core']
lint:
    cargo clippy {{lint_args}} -- -D warnings

[working-directory: 'core']
test:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "${FLASH_RELEASE_CHECK:-}" = 1 ]; then
        cargo nextest run {{test_args}}
    else
        cargo nextest run {{test_args}} -E 'not group(=heavy)'
    fi

[working-directory: 'core']
test-heavy:
    cargo nextest run {{test_args}} -E 'group(=heavy)'

# Regenerates the design code and design/TOKENS.md from design/tokens.
[working-directory: 'core']
tokens:
    cargo xtask tokens

# Fails on an invalid token file, a text colour under its contrast minimum, or stale generated files.
[working-directory: 'core']
tokens-check:
    cargo xtask tokens --check

# Regenerates core/flash-core/src/plugins/calculator/places/ from the vendored IANA tab files and aliases.
[working-directory: 'core']
places:
    cargo xtask places

# Fails when places.rs is out of date with core/flash-core/data/tz/.
[working-directory: 'core']
places-check:
    cargo xtask places --check

# Fails on a colour, font size or weight, or UI metric written into the Mac app's sources instead of
# read from the design tokens (the adapter folder is the one exception).
[working-directory: 'core']
ui-values:
    cargo xtask ui-values

# Fails when a non-allowlisted Rust crate omits #![forbid(unsafe_code)] or a non-test source file exceeds 1,000 lines.
[working-directory: 'core']
guards:
    cargo xtask guards

# Regenerates flash.h and the C# bindings after a bridge change.
[working-directory: 'core']
gen:
    cargo xtask gen

[working-directory: 'core']
header-check: header-compile
    cargo xtask gen --check header

# The header compiles as C11 and C2x with its struct sizes and offsets pinned. The gate runs
# on a Mac; a machine without a C compiler skips it.
[working-directory: 'core']
header-compile:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! command -v cc >/dev/null; then
        echo "header-compile: no cc, skipped"
        exit 0
    fi
    for std in c11 c2x; do
        cc -std="$std" -Wall -Wextra -Werror -fsyntax-only flash-ffi/abi/check.c
    done
    echo "header-compile: flash.h compiles as C11 and C2x with its sizes and offsets"

# Bridge v1 is frozen, so apps built against it keep working: any difference from flash-ffi/abi/v1 fails until `just freeze`
# records an additive change on purpose.
[working-directory: 'core']
abi-freeze-check:
    cargo xtask freeze --check

# Records an additive bridge change in the frozen copy; a breaking one is refused (bridge v2).
[working-directory: 'core']
freeze:
    cargo xtask freeze --update

# Both checks always run, so a stale file also reports which export names are missing where.
[working-directory: 'core']
bindings-check:
    status=0; cargo xtask gen --check bindings || status=1; cargo xtask names || status=1; exit $status

[working-directory: 'core']
deny:
    cargo deny check

# nucleo-matcher is a comparison matcher for tests and benches only; release builds must not link it.
# Fewer third-party crates in shipped code: toml stays out of it (only cbindgen and xtask use it), and
# an own log writer stands in for tracing-subscriber and tracing-appender.
# flash-testkit (test scratch folders) is a dev-dependency only.
[working-directory: 'core']
release-deps-check:
    #!/usr/bin/env bash
    set -euo pipefail
    tree="$(cargo tree --locked -p flash-ffi -e normal --prefix none)"
    status=0
    for crate in nucleo-matcher toml tracing-subscriber tracing-appender flash-testkit schemars; do
        if grep -q "^$crate " <<<"$tree"; then
            echo "$crate is in the release dependency tree of flash-ffi" >&2
            status=1
        fi
    done
    # A failing inverse tree (two toml versions, say) must fail the gate, not hide its users. Only
    # stdout is parsed: cargo writes status lines (a wait for the build lock) to stderr, which is
    # read only when the call fails.
    errors="$(mktemp)"
    trap 'rm -f "$errors"' EXIT
    if ! users="$(cargo tree --locked --workspace -e normal,dev,build -i toml --prefix none 2>"$errors")"; then
        if grep -q "did not match any packages" "$errors"; then
            users=""
        else
            echo "cannot list the users of toml: $(cat "$errors")" >&2
            exit 1
        fi
    fi
    others="$(awk 'NR > 1 { print $1 }' <<<"$users" | sort -u | grep -v -x -e cbindgen -e xtask || true)"
    if [ -n "$others" ]; then
        echo "toml is used by more than cbindgen and xtask: $(tr '\n' ' ' <<<"$others")" >&2
        status=1
    fi
    # The test-only hooks and banned crates never reach any shipped build.
    ffi_tree="$(cargo tree --locked -p flash-ffi -e normal,features --prefix none)"
    for crate in wasmtime cranelift-codegen tokio hyper wasmtime-wasi flate2; do
        if grep -q "^$crate " <<<"$ffi_tree"; then
            echo "$crate is in the release dependency tree of flash-ffi" >&2
            status=1
        fi
    done
    for feat in 'flash-plugin-host feature "test-hooks"' 'flash-http feature "test-hooks"' 'flash-plugin-capabilities feature "test-hooks"'; do
        if grep -q "$feat" <<<"$ffi_tree"; then
            echo "$feat is on in the release tree of flash-ffi" >&2
            status=1
        fi
    done
    # flash-cli is a second shipped binary: no banned crates, no test-hooks, and never flash-core or wasmtime.
    cli_tree="$(cargo tree --locked -p flash-cli -e normal,features --prefix none)"
    for crate in nucleo-matcher toml tracing-subscriber tracing-appender flash-testkit schemars flash-core wasmtime cranelift-codegen tokio hyper wasmtime-wasi flate2; do
        if grep -q "^$crate " <<<"$cli_tree"; then
            echo "$crate is in the release dependency tree of flash-cli" >&2
            status=1
        fi
    done
    for feat in 'flash-plugin-host feature "test-hooks"' 'flash-http feature "test-hooks"' 'flash-plugin-capabilities feature "test-hooks"'; do
        if grep -q "$feat" <<<"$cli_tree"; then
            echo "$feat is on in the release tree of flash-cli" >&2
            status=1
        fi
    done
    # flash-box is the sandbox helper: no network, no core, no tokio/hyper/wasmtime-wasi/flate2, no test-hooks.
    box_tree="$(cargo tree --locked -p flash-box -e normal,features --prefix none)"
    for crate in nucleo-matcher toml tracing-subscriber tracing-appender flash-testkit schemars flash-core flash-http ring tokio hyper wasmtime-wasi flate2; do
        if grep -q "^$crate " <<<"$box_tree"; then
            echo "$crate is in the release dependency tree of flash-box" >&2
            status=1
        fi
    done
    if grep -q 'flash-box feature "test-hooks"' <<<"$box_tree"; then
        echo "flash-box's test-hooks feature is on in the release tree of flash-box" >&2
        status=1
    fi
    # flash-shell is the Windows shell helper: Win32 and serde only; no core, no network, no plugin runtime.
    shell_tree="$(cargo tree --locked -p flash-shell -e normal,features --prefix none --target all)"
    for crate in nucleo-matcher toml tracing-subscriber tracing-appender flash-testkit schemars flash-core flash-http ring tokio hyper wasmtime cranelift-codegen wasmtime-wasi flate2; do
        if grep -q "^$crate " <<<"$shell_tree"; then
            echo "$crate is in the release dependency tree of flash-shell" >&2
            status=1
        fi
    done
    if [ "$status" -ne 0 ]; then
        exit 1
    fi
    echo "release dependencies ok: flash-ffi, flash-cli, flash-box, and flash-shell trees clean; toml only under cbindgen and xtask"

# The SQLite crates wait for the Windows PC, where they can be built; the pure-Rust ones are checked here.
[working-directory: 'core']
windows-check:
    cargo check {{windows_check_args}}

# The cloud site builds the shared wire types for the browser.
[working-directory: 'core']
wasm-check:
    cargo check {{wasm_check_args}}

# Fails unless FLASH_NODE resolved to Node.js 24.12 or newer: the plugin SDK and the plugin process
# tests need type stripping, which is stable from 24.12.
node-check:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -z "$FLASH_NODE" ]; then
        echo "node-check: no Node.js found; install Node.js 24.12 or newer, or set FLASH_NODE to its node" >&2
        exit 1
    fi
    "$FLASH_NODE" -e 'const [a, b] = process.versions.node.split(".").map(Number); if (a < 24 || (a === 24 && b < 12)) { console.error(`node-check: Node.js ${process.versions.node} at ${process.execPath} is older than 24.12`); process.exit(1); }'
    echo "node-check: Node.js $("$FLASH_NODE" --version) at $FLASH_NODE"

# Installs the SDK's pinned TypeScript once per clone (network); npm comes from FLASH_NODE's folder.
sdk-setup: node-check
    cd sdk && PATH="$(dirname "$FLASH_NODE"):$PATH" npm ci --no-audit --no-fund

# tsc over the SDK (its types, the runner, its tests, the generated fixture check and the host's
# fixture plugins) and the example plugin, then the runner tests on real Node.
sdk-check: node-check
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob
    tsc="sdk/node_modules/typescript/bin/tsc"
    if [ ! -f "$tsc" ]; then
        echo "sdk-check: TypeScript is not installed; run 'just sdk-setup' once" >&2
        exit 1
    fi
    "$FLASH_NODE" "$tsc" -p sdk
    for plugin in plugins/*/; do
        "$FLASH_NODE" "$tsc" -p "$plugin"
    done
    "$FLASH_NODE" --test sdk/test/*.test.mts
    unit_tests=(plugins/*/test/*.unit.test.mts)
    if [ ${#unit_tests[@]} -gt 0 ]; then
        "$FLASH_NODE" --test "${unit_tests[@]}"
    fi
    echo "sdk-check: tsc, runner tests, and plugin unit tests passed"

# The committed plugin protocol schemas, their TypeScript types, the API reference and the vendored
# SDK copies match the protocol crate.
[working-directory: 'core']
protocol-check:
    cargo xtask protocol --check

# Static library + header + module map as the XCFramework the Swift package links.
xcframework:
    #!/usr/bin/env bash
    set -euo pipefail
    (cd core && cargo build {{xcframework_ffi_args}})
    lib="{{cargo_target}}/aarch64-apple-darwin/release/libflash_ffi.a"
    stamp_file="{{cargo_target}}/xcframework.sha256"
    stamp="$(shasum -a 256 "$lib" core/flash-ffi/include/flash.h apps/mac/FlashCore/module/module.modulemap)"
    if [ -f "{{xcframework_dir}}/Info.plist" ] && [ -f "{{xcframework_dir}}/macos-arm64/libflash_ffi.a" ] && [ -f "$stamp_file" ] && [ "$(cat "$stamp_file")" = "$stamp" ]; then
        echo "xcframework: up to date"
        exit 0
    fi
    rm -rf "{{cargo_target}}/xcframework-headers"
    mkdir -p "{{cargo_target}}/xcframework-headers"
    cp core/flash-ffi/include/flash.h apps/mac/FlashCore/module/module.modulemap "{{cargo_target}}/xcframework-headers/"
    rm -rf {{xcframework_dir}}
    xcodebuild -create-xcframework -library "$lib" -headers "{{cargo_target}}/xcframework-headers" -output {{xcframework_dir}}
    printf '%s\n' "$stamp" > "$stamp_file"

swift-format-check:
    swift format lint --strict --recursive apps/mac

swift-test: xcframework
    swift test --package-path apps/mac/FlashCore

mac_pkg := "apps/mac/Flash"
mac_app := mac_pkg + "/.build/app/Flash.app"

# The steps the full real-app driver records as they pass, in the fixed order it runs them;
# mac-ui-test compares the record with this list, so a step that failed, was skipped or ran out of
# order fails.
mac_ui_steps := "shortcut_to_window_within_budget hotkey_opens_panel_with_focus escape_hides_and_focus_returns typing_updates_rows idle_cost_within_budget memory_stable_after_50_cycles machine_rescan_budget enter_opens_apps panel_shows_over_full_screen_app hotkey_conflict_outcome shortcut_to_window_with_empty_state system_commands_route_to_runner hardened_runtime_allows_apple_events enter_on_calculator_copies enter_on_quicklink_opens_url command_k_pin_and_hide command_k_app_actions_follow_running app_actions_on_own_instance clipboard_history_scope_is_empty whats_new_row_after_update settings_window_opens_and_closes recorder_changes_launcher_hotkey command_hotkey_runs_command paste_into_textedit cold_first_show_with_pins_within_budget access_granted_without_a_second_prompt snippet_editor_adds_snippets_and_the_tap_gets_keys snippet_types_into_textedit snippet_pastes_multiline_and_restores_clipboard paste_key_follows_turkish_f_layout dead_key_and_marked_text user_types_during_expansion secure_input_pauses_snippets copy_enters_history_and_pasteboard_access ignored_app_copy_is_not_recorded enter_pastes_clip_and_cmd_enter_copies clip_pin_and_kind_filter onboarding_sheet_and_deep_link idle_watchers_on_vs_off expand_switch_removes_the_tap long_snippet_always_pastes welcome_window_first_launch typing_cost copy_cost expansion_latency memory_after_100_copies_and_100_expansions search_files_row_enters_the_scope first_scan_progress_and_ready files_scope_finds_by_fuzzy_name root_shows_files_from_three_chars enter_opens_a_folder_in_finder cmd_enter_reveals_in_finder quick_look_opens_follows_and_closes command_k_lists_file_actions_and_copies_path share_picker_opens_and_closes live_changes_reach_the_index restart_resumes_from_history full_disk_access_step_in_welcome files_latency files_idle_on_vs_off scan_memory_and_search_growth esc_clears_before_hiding fallback_opens_files_with_text command_digit_opens_row launcher_keeps_one_frame launcher_matches_design plugin_uuid script_command_compact settings_pane_opens_by_url apple_shortcut_runs_through_the_core kill_process_scope_finds_own_port end_process_probe_on_own_child audio_scope_marks_current_output timer_row_starts_lists_and_cancels pomodoro_and_keep_awake_rows_follow_state status_item_shows_only_while_running idle_and_show_with_a_running_pomodoro selected_text_replaces_in_textedit selected_text_copy_route_leaves_no_clip selected_text_without_selection_uses_history selected_text_show_latency selected_text_show_latency_64k window_commands_place_a_test_window window_layout_places_a_test_window dev_uuid_command_copies dev_password_is_concealed color_rows_copy_each_format selected_text_formats_json switch_windows_lists_and_focuses window_actions_follow_the_row launcher_page_and_section_keys query_recall template_types_the_date_and_places_the_caret template_inserts_the_clipboard template_pastes_from_the_panel layout_switches_and_comes_back show_on_policies menu_items_lists_the_front_apps_menus menu_item_press_reaches_the_document calculator_reads_units_and_zones item_link_shows_a_row search_link_opens_the_files_scope calculator_history_scope projects_scope_lists_and_records_open obsidian_scope_creates_by_url_record shell_runs_and_lists_output terminal_rows_record_their_route homebrew_scope_lists_and_installs onepassword_copy_is_concealed_and_cleared bitwarden_unlocks_copies_and_locks text_tools_scopes_and_qr monitor_scope_updates_while_open ip_scope_lists_this_macs_address bluetooth_and_wifi_fixtures app_actions_page_shows_the_state app_actions_row_in_welcome account_signed_out_sends_nothing account_page_offline host_services_keychain_roundtrip plugin_review_install plugin_settings_required store_native_install_and_uninstall"

# The lean real-OS suite (`just mac-ui-os`, about 2-3 minutes): only the steps that need macOS
# WindowServer, Carbon hotkeys, CGEventTap, Turkish F layout, TextEdit/Finder/Quick Look/AX IPC,
# live codesign/Automation probes, wall-clock latency budgets, or pixel captures.
mac_ui_os_steps := "shortcut_to_window_within_budget hotkey_opens_panel_with_focus escape_hides_and_focus_returns idle_cost_within_budget machine_rescan_budget enter_opens_apps panel_shows_over_full_screen_app hotkey_conflict_outcome hardened_runtime_allows_apple_events paste_into_textedit cold_first_show_with_pins_within_budget access_granted_without_a_second_prompt snippet_editor_adds_snippets_and_the_tap_gets_keys snippet_types_into_textedit snippet_pastes_multiline_and_restores_clipboard paste_key_follows_turkish_f_layout secure_input_pauses_snippets copy_enters_history_and_pasteboard_access enter_opens_a_folder_in_finder cmd_enter_reveals_in_finder quick_look_opens_follows_and_closes launcher_matches_design selected_text_replaces_in_textedit selected_text_show_latency window_commands_place_a_test_window menu_item_press_reaches_the_document item_link_shows_a_row"

# The Mac app's logic tests (no window shown).
mac-test: xcframework
    swift test --package-path {{mac_pkg}} --skip FlashUITests

# Builds the static Metal-embedded whisper-cli and whisper-server helpers (arm64, zero external dylibs).
mac-whisper-helper:
    bash scripts/build-whisper-helper.sh

# Builds Flash.app: release binary, Info.plist from the template, icon, release notes and the
# Apple Development signature.
mac-app: xcframework
    #!/usr/bin/env bash
    set -euo pipefail
    started=$SECONDS
    pkg="{{mac_pkg}}"
    swift_cfg="${FLASH_MAC_SWIFT_CONFIG:-release}"
    build_log="{{cargo_target}}/mac-app-build.log"
    swift build -c "$swift_cfg" --package-path "$pkg" --product Flash >"$build_log" 2>&1 || { tail -n 80 "$build_log" >&2; exit 1; }
    tail -n 3 "$build_log"
    # The deployment target is set once for every build. ld's warning only shows when this
    # run relinks, so the gate is the minos of every object (LC_BUILD_VERSION, mach-o/loader.h) in
    # the core library and the app binary: none may be newer than the target.
    if grep -q "built for newer macOS version" "$build_log"; then
        echo "mac-app: ld linked objects built for a newer macOS than the deployment target" >&2
        exit 1
    fi
    bin="$(swift build -c "$swift_cfg" --package-path "$pkg" --show-bin-path)"
    (cd core && cargo build {{mac_helpers_args}})
    cli_bin="{{cargo_target}}/aarch64-apple-darwin/release/flash"
    box_bin="{{cargo_target}}/aarch64-apple-darwin/release/flash-box"
    target="$(awk -F'"' '/^MACOSX_DEPLOYMENT_TARGET/ { print $2 }' core/.cargo/config.toml)"
    [ -n "$target" ] || { echo "mac-app: no MACOSX_DEPLOYMENT_TARGET in core/.cargo/config.toml" >&2; exit 1; }
    newer="$(otool -l "{{xcframework_dir}}"/*/libflash_ffi.a "$bin/Flash" "$cli_bin" "$box_bin" | awk -v t="$target" '$1 == "minos" { split($2, v, "."); split(t, w, "."); if (v[1] + 0 > w[1] + 0 || (v[1] + 0 == w[1] + 0 && v[2] + 0 > w[2] + 0)) print $2 }' | sort -u)"
    if [ -n "$newer" ]; then
        echo "mac-app: objects built for macOS $newer, newer than the deployment target $target" >&2
        exit 1
    fi
    cargo_version="$(awk '/^\[workspace\.package\]/ { in_pkg = 1; next } /^\[/ { in_pkg = 0 } in_pkg && $1 == "version" { gsub(/"/, "", $3); print $3 }' core/Cargo.toml)"
    [ -n "$cargo_version" ] || { echo "mac-app: no [workspace.package] version in core/Cargo.toml" >&2; exit 1; }
    short_version="$cargo_version"
    bundle_version="$cargo_version"
    if [ -n "${FLASH_RELEASE_TAG:-}" ]; then
        tag_ver="${FLASH_RELEASE_TAG#v}"
        if [[ "$tag_ver" =~ ^([0-9]+\.[0-9]+\.[0-9]+)(-[0-9A-Za-z.-]+)?$ ]]; then
            short_version="$tag_ver"
            base_ver="${BASH_REMATCH[1]}"
            if [[ "$tag_ver" =~ -nightly\.([0-9]{8})\.([0-9]+)$ ]]; then
                bundle_version="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}"
            else
                bundle_version="$base_ver"
            fi
        fi
    fi
    channel="${FLASH_RELEASE_CHANNEL:-stable}"
    bundle_id="app.flashlauncher.flash"
    app_name="Flash"
    app="{{mac_app}}"
    case "$channel" in
        stable)
            icon_dir="$pkg/Bundle/AppIcon.icon"
            iconset_dir="$pkg/Bundle/AppIcon.iconset"
            layer_prefix="layer-kor-"
            search_prefix="SearchMark-"
            ;;
        nightly)
            icon_dir="$pkg/Bundle/AppIcon-nightly.icon"
            iconset_dir="$pkg/Bundle/AppIcon-nightly.iconset"
            layer_prefix="layer-nightly-"
            search_prefix="SearchMark-nightly-"
            ;;
        *) echo "mac-app: FLASH_RELEASE_CHANNEL must be 'stable' or 'nightly' (got '$channel')" >&2; exit 1 ;;
    esac
    commit_sha="${FLASH_BUILD_COMMIT:-$(git rev-parse --short=7 HEAD 2>/dev/null || echo dev)}"
    schema_version="$(python3 -c 'import re, pathlib; text = pathlib.Path("core/flash-store/src/migrations.rs").read_text(encoding="utf-8"); m = re.search(r"pub static STEPS: &\[Step\] = &\[(.*?)\n\];", text, re.S); print(len(re.findall(r"^\s{4}Step\s*\{", m.group(1), re.M))) if m else exit(1)')"
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Helpers"
    sed -e "s/@VERSION@/$short_version/g" \
        -e "s/@BUILD_VERSION@/$bundle_version/g" \
        -e "s/@CHANNEL@/$channel/g" \
        -e "s/@COMMIT@/$commit_sha/g" \
        -e "s/@SCHEMA_VERSION@/$schema_version/g" \
        -e "s/@BUNDLE_ID@/$bundle_id/g" \
        -e "s/@APP_NAME@/$app_name/g" \
        "$pkg/Bundle/Info.plist" >"$app/Contents/Info.plist"
    cp "$bin/Flash" "$app/Contents/MacOS/Flash"
    cp "$cli_bin" "$app/Contents/Helpers/flash"
    cp "$box_bin" "$app/Contents/Helpers/flash-box"
    whisper_helper="${FLASH_WHISPER_HELPER:-{{cargo_target}}/whisper-cpp/v1.9.6/whisper-cli}"
    whisper_server_helper="${FLASH_WHISPER_SERVER_HELPER:-{{cargo_target}}/whisper-cpp/v1.9.6/whisper-server}"
    copy_whisper_helper() {
        local src="$1" name="$2"
        [ -x "$src" ] || return 1
        local newer
        newer="$(otool -l "$src" | awk -v t="$target" '$1 == "minos" { split($2, v, "."); split(t, w, "."); if (v[1] + 0 > w[1] + 0 || (v[1] + 0 == w[1] + 0 && v[2] + 0 > w[2] + 0)) print $2 }' | sort -u)"
        if [ -n "$newer" ]; then
            echo "mac-app: $name built for macOS $newer, newer than the deployment target $target" >&2
            exit 1
        fi
        cp "$src" "$app/Contents/Helpers/$name"
        chmod 755 "$app/Contents/Helpers/$name"
    }
    for pair in "whisper-cli:$whisper_helper" "whisper-server:$whisper_server_helper"; do
        helper_name="${pair%%:*}"
        helper_src="${pair#*:}"
        if ! copy_whisper_helper "$helper_src" "$helper_name"; then
            if [ "${FLASH_REQUIRE_WHISPER_HELPER:-0}" = "1" ]; then
                echo "mac-app: required $helper_name helper not found at $helper_src (run 'just mac-whisper-helper')" >&2
                exit 1
            fi
        fi
    done
    # macOS 26 and later draw the layered Liquid Glass icon (default, dark, clear, tinted) from
    # Assets.car, named by CFBundleIconName; older readers of the bundle fall back to the .icns of
    # the classic iconset. actool writes its own AppIcon.icns too, so only its Assets.car is kept.
    icon_out="{{cargo_target}}/mac-app-icon-${channel}"
    icon_stamp_file="{{cargo_target}}/mac-app-icon-${channel}.sha256"
    icon_stamp="$({ find "$icon_dir" "$iconset_dir" -type f -print0 | LC_ALL=C sort -z | xargs -0 shasum -a 256; printf 'target=%s channel=%s\n' "$target" "$channel"; } | shasum -a 256)"
    icon_cached=0
    if [ "${FLASH_RELEASE_CHECK:-}" != 1 ] \
        && [ -f "$icon_out/Assets.car" ] \
        && [ -f "$icon_out/AppIcon.icns" ] \
        && [ -f "$icon_stamp_file" ] \
        && [ "$(cat "$icon_stamp_file")" = "$icon_stamp" ]; then
        cp "$icon_out/Assets.car" "$app/Contents/Resources/Assets.car"
        cp "$icon_out/AppIcon.icns" "$app/Contents/Resources/AppIcon.icns"
        icon_cached=1
    else
        rm -rf "$icon_out"
        mkdir -p "$icon_out/src"
        cp -R "$icon_dir" "$icon_out/src/AppIcon.icon"
        xcrun actool "$icon_out/src/AppIcon.icon" --compile "$icon_out" --platform macosx \
            --minimum-deployment-target "$target" --app-icon AppIcon \
            --output-partial-info-plist "$icon_out/partial.plist" --output-format human-readable-text \
            --warnings --errors --notices >"$icon_out/actool.txt" 2>&1 \
            || { cat "$icon_out/actool.txt" >&2; echo "mac-app: actool failed" >&2; exit 1; }
        # actool exits 0 on a missing or broken input and only says so in its report.
        if grep -qE ": (warning|error):|com\.apple\.actool\.(document\.)?(warnings|errors)" "$icon_out/actool.txt" \
            || [ ! -f "$icon_out/Assets.car" ]; then
            cat "$icon_out/actool.txt" >&2
            echo "mac-app: actool reported a warning or an error for $(basename "$icon_dir")" >&2
            exit 1
        fi
        iconutil -c icns "$iconset_dir" -o "$icon_out/AppIcon.icns"
        cp "$icon_out/Assets.car" "$app/Contents/Resources/Assets.car"
        cp "$icon_out/AppIcon.icns" "$app/Contents/Resources/AppIcon.icns"
    fi
    # The footer's mark: the design glyph, drawn as a template image the app tints.
    cp design/icon/svg/flash-glyph.svg "$app/Contents/Resources/FlashMark.svg"
    # The search row's mark in both appearances (rendered by design/icon/build.js).
    for variant in light.png light@2x.png dark.png dark@2x.png; do
        cp "$pkg/Bundle/SearchMark/${search_prefix}${variant}" "$app/Contents/Resources/SearchMark-${variant}"
    done
    # Bundled Store icons (SwiftPM resource bundle + direct folder for Bundle.main fallback).
    if [ -d "$bin/Flash_FlashKit.bundle" ]; then
        cp -R "$bin/Flash_FlashKit.bundle" "$app/Contents/Resources/Flash_FlashKit.bundle"
    fi
    cp -R "$pkg/Sources/FlashKit/Resources/StoreIcons" "$app/Contents/Resources/StoreIcons"
    plist="$app/Contents/Info.plist"
    plutil -lint "$plist"
    status=0
    expect() {
        local got
        got="$(/usr/libexec/PlistBuddy -c "Print :$1" "$plist" 2>/dev/null || true)"
        if [ "$got" != "$2" ]; then
            echo "mac-app: $1 is '$got', expected '$2'" >&2
            status=1
        fi
    }
    expect CFBundleIdentifier "$bundle_id"
    expect CFBundleName "$app_name"
    expect CFBundleDisplayName "$app_name"
    expect CFBundleExecutable Flash
    expect LSUIElement true
    expect LSMinimumSystemVersion 26.0
    expect CFBundleIconFile AppIcon.icns
    expect CFBundleIconName AppIcon
    expect CFBundleShortVersionString "$short_version"
    expect CFBundleVersion "$bundle_version"
    expect FlashReleaseChannel "$channel"
    expect FlashBuildCommit "$commit_sha"
    expect FlashSchemaVersion "$schema_version"
    # Usage descriptions required for Apple events (system commands), Contacts, Reminders, and opt-in Local Network plugins.
    for key in NSAppleEventsUsageDescription NSContactsUsageDescription NSRemindersFullAccessUsageDescription NSLocalNetworkUsageDescription; do
        [ -n "$(/usr/libexec/PlistBuddy -c "Print :$key" "$plist" 2>/dev/null || true)" ] || { echo "mac-app: $key is missing or empty" >&2; status=1; }
    done
    [ -f "$app/Contents/Resources/AppIcon.icns" ] || { echo "mac-app: AppIcon.icns is missing" >&2; status=1; }
    [ -f "$app/Contents/Resources/FlashMark.svg" ] || { echo "mac-app: FlashMark.svg is missing" >&2; status=1; }
    for mark in SearchMark-light.png SearchMark-light@2x.png SearchMark-dark.png SearchMark-dark@2x.png; do
        [ -f "$app/Contents/Resources/$mark" ] || { echo "mac-app: $mark is missing" >&2; status=1; }
    done
    # The compiled icon must hold AppIcon with a light and a dark stack: an appearance key the
    # compiler does not know is dropped without an error, which would ship the light icon in dark mode.
    car_info="$(xcrun assetutil --info "$app/Contents/Resources/Assets.car" 2>/dev/null || true)"
    grep -q '"Name" : "AppIcon"' <<<"$car_info" || { echo "mac-app: Assets.car holds no AppIcon" >&2; status=1; }
    for look in NSAppearanceNameAqua NSAppearanceNameDarkAqua; do
        grep -q "\"Appearance\" : \"$look\"" <<<"$car_info" || { echo "mac-app: Assets.car has no $look icon" >&2; status=1; }
    done
    # Each appearance's icon group must name its own pair of layers. A swapped mapping in
    # icon.json compiles without a warning and would show the dark icon in light mode, so the
    # groups are read one by one (assetutil prints one top-level object per group).
    icon_layers() {
        { xcrun assetutil --info "$1" 2>/dev/null || true; } | awk '
            /^  \{/ { app = ""; type = ""; layers = ""; next }
            /^    "Appearance" : / { v = $3; gsub(/[",]/, "", v); app = v }
            /^    "AssetType" : / { v = $3; gsub(/[",]/, "", v); type = v }
            /"Name" : "AppIcon_Assets\\\/layer-/ { n = $0; sub(/.*AppIcon_Assets\\\//, "", n); gsub(/[",]/, "", n); layers = layers " " n }
            /^  \}/ { if (type == "IconGroup" && (app == "NSAppearanceNameAqua" || app == "NSAppearanceNameDarkAqua")) print app ":" layers }
        ' | sort
    }
    want_layers="$(printf '%s\n' "NSAppearanceNameAqua: ${layer_prefix}light-background ${layer_prefix}light-rows" "NSAppearanceNameDarkAqua: ${layer_prefix}background ${layer_prefix}rows")"
    if [ "$(icon_layers "$app/Contents/Resources/Assets.car")" != "$want_layers" ]; then
        echo "mac-app: Assets.car does not give each appearance its own layers: $(icon_layers "$app/Contents/Resources/Assets.car" | tr '\n' ';')" >&2
        status=1
    fi
    # The check must bite: the same icon with the light and dark pairs swapped has to fail it.
    if [ "$icon_cached" = 0 ]; then
        swap="$icon_out/swapped"
        mkdir -p "$swap/out"
        cp -R "$icon_dir" "$swap/AppIcon.icon"
        sed -i '' -e "s/\"${layer_prefix}light-/\"swap-/g" -e "s/\"${layer_prefix}/\"${layer_prefix}light-/g" -e "s/\"swap-/\"${layer_prefix}/g" "$swap/AppIcon.icon/icon.json"
        xcrun actool "$swap/AppIcon.icon" --compile "$swap/out" --platform macosx --minimum-deployment-target "$target" \
            --app-icon AppIcon --output-partial-info-plist "$swap/out/partial.plist" >/dev/null 2>&1 || true
        swapped="$(icon_layers "$swap/out/Assets.car")"
        if [ -z "$swapped" ] || [ "$swapped" = "$want_layers" ]; then
            echo "mac-app: the icon layer check did not catch a swapped light and dark mapping" >&2
            status=1
        fi
        if [ "$status" -eq 0 ]; then
            printf '%s\n' "$icon_stamp" >"$icon_stamp_file"
        fi
    fi
    [ -s "$app/Contents/Helpers/flash" ] || { echo "mac-app: Contents/Helpers/flash is missing or empty" >&2; status=1; }
    [ -s "$app/Contents/Helpers/flash-box" ] || { echo "mac-app: Contents/Helpers/flash-box is missing or empty" >&2; status=1; }
    [ "$(basename "$app")" = "${app_name}.app" ] || { echo "mac-app: the bundle is not named ${app_name}.app" >&2; status=1; }
    [ "$status" -eq 0 ] || exit 1
    echo "mac-app: plist ok ($bundle_id, $app_name, LSUIElement, 26.0, AppIcon.icns + Assets.car AppIcon light and dark, each with its own layers, version $short_version, build $bundle_version, channel $channel)"
    # The bundle's release notes for this version: its CHANGELOG.md section, else one line.
    notes="$app/Contents/Resources/WhatsNew.md"
    if [ -f CHANGELOG.md ] && grep -q "^## $short_version " CHANGELOG.md; then
        awk -v v="$short_version" '$0 ~ "^## " { if (on) exit; if (index($0, "## " v " ") == 1) on = 1 } on' CHANGELOG.md >"$notes"
    else
        echo "No release notes for this build." >"$notes"
    fi
    just _mac-sign "$app"
    echo "mac-app: done in $((SECONDS - started)) s"

# Signs nested helpers inside-out and then Flash.app with the Apple Development certificate, the
# hardened runtime and Flash.entitlements, verifies the signature and checks that both runtime and
# entitlement checks bite. Never prints the signing identity, its hash, Team ID or DR.
_mac-sign app:
    #!/usr/bin/env bash
    set -euo pipefail
    pkg="{{mac_pkg}}"
    app="{{app}}"
    ent="$pkg/Bundle/Flash.entitlements"
    bite="{{cargo_target}}/mac-app-sign-bite"
    trap 'rm -rf "$bite"' EXIT
    # Signed with an Apple Development certificate by default (macOS ties privacy grants to the
    # designated requirement, which an ad-hoc signature changes on every build). Local and OSS
    # contributors without a paid certificate may opt into ad-hoc signing with FLASH_SIGN_IDENTITY=-
    # outside release-check. Never print the signing identity, its hash, Team ID, or DR.
    identity="${FLASH_SIGN_IDENTITY:-}"
    team_filter="${FLASH_SIGN_TEAM:-}"
    is_adhoc=0
    if [ "$identity" = "-" ]; then
        if [ -n "${FLASH_RELEASE_CHECK:-}" ]; then
            echo "mac-app: ad-hoc signing (FLASH_SIGN_IDENTITY=-) is not allowed in release-check" >&2
            exit 1
        fi
        is_adhoc=1
    elif [ -z "$identity" ]; then
        if [ -n "$team_filter" ]; then
            matches="$(security find-identity -v -p codesigning | awk -v team="($team_filter)" '/"Apple Development:/ && index($0, team) > 0 { print $2 }')"
        else
            matches="$(security find-identity -v -p codesigning | awk '/"Apple Development:/ { print $2 }')"
        fi
        if [ "$(printf '%s' "$matches" | grep -c .)" = 1 ]; then
            identity="$matches"
        fi
    elif ! security find-identity -v -p codesigning | grep -qF -- "$identity"; then
        identity=""
    fi
    [ -n "$identity" ] || { echo "mac-app: need exactly one valid Apple Development identity (set FLASH_SIGN_TEAM to narrow, FLASH_SIGN_IDENTITY to pick one, or FLASH_SIGN_IDENTITY=- for a local ad-hoc dev build); an expired certificate is not listed." >&2; exit 1; }
    plutil -lint "$ent" >/dev/null || { echo "mac-app: Flash.entitlements failed plutil -lint" >&2; exit 1; }
    [ -z "$(LC_ALL=C tr -d '\000-\177' <"$ent")" ] || { echo "mac-app: Flash.entitlements contains non-ASCII bytes or a BOM" >&2; exit 1; }
    [ "$(head -c 5 "$ent")" = '<?xml' ] || { echo "mac-app: Flash.entitlements is not an XML property list" >&2; exit 1; }
    plist_entries() {
        /usr/libexec/PlistBuddy -c Print "$1" 2>/dev/null \
            | awk '/^[[:space:]]+[^[:space:]]+ = / { gsub(/^[[:space:]]+|[[:space:]]+$/, ""); print }' \
            | sort
    }
    check_runtime() {
        local cd_line
        cd_line="$(codesign -dv "$1" 2>&1 | grep '^CodeDirectory' || true)"
        grep -qE 'flags=.*\(([^)]*,)?runtime(,[^)]*)?\)' <<<"$cd_line"
    }
    check_entitlements() {
        local target="$1" want_file="$2" tmp="$bite/ent.plist" want got
        codesign -d --entitlements - --xml "$target" 2>/dev/null >"$tmp"
        [ -s "$tmp" ] && plutil -lint "$tmp" >/dev/null 2>&1 || return 1
        want="$(plist_entries "$want_file")"
        got="$(plist_entries "$tmp")"
        [ -n "$want" ] && [ "$got" = "$want" ] || return 1
        ! grep -qv ' = true$' <<<"$got" || return 1
        ! grep -q '^com\.apple\.security\.get-task-allow ' <<<"$got" || return 1
    }
    # Sign inside-out (nested helpers first, then outer bundle), never --deep; use Apple's secure
    # timestamp server for distribution builds (required by notarytool) and skip it on dev builds.
    ts_flag="--timestamp=none"
    if [ "${FLASH_SIGN_TIMESTAMP:-0}" = "1" ]; then
        ts_flag="--timestamp"
    fi
    bundle_id="$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$app/Contents/Info.plist")"
    codesign --force "$ts_flag" --sign "$identity" --options runtime --entitlements "$pkg/Bundle/FlashBox.entitlements" -i "${bundle_id}.box" "$app/Contents/Helpers/flash-box" >/dev/null 2>&1 || { echo "mac-app: codesign failed for flash-box helper" >&2; exit 1; }
    codesign --verify --strict "$app/Contents/Helpers/flash-box"
    check_runtime "$app/Contents/Helpers/flash-box" || { echo "mac-app: flash-box helper is missing the hardened runtime flag" >&2; exit 1; }
    box_ent="$(codesign -d --entitlements - --xml "$app/Contents/Helpers/flash-box" 2>/dev/null || true)"
    grep -q "com.apple.security.app-sandbox" <<<"$box_ent" || { echo "mac-app: flash-box missing app-sandbox entitlement" >&2; exit 1; }
    grep -q "com.apple.security.cs.allow-jit" <<<"$box_ent" || { echo "mac-app: flash-box missing allow-jit entitlement" >&2; exit 1; }
    codesign --force "$ts_flag" --sign "$identity" --options runtime -i "${bundle_id}.cli" "$app/Contents/Helpers/flash" >/dev/null 2>&1 || { echo "mac-app: codesign failed for flash helper" >&2; exit 1; }
    codesign --verify --strict "$app/Contents/Helpers/flash"
    check_runtime "$app/Contents/Helpers/flash" || { echo "mac-app: flash helper is missing the hardened runtime flag" >&2; exit 1; }
    sign_whisper_helper() {
        local path="$1" label="$2" ident="$3"
        [ -x "$path" ] || return 0
        codesign --force "$ts_flag" --sign "$identity" --options runtime -i "$ident" "$path" >/dev/null 2>&1 || { echo "mac-app: codesign failed for $label helper" >&2; exit 1; }
        codesign --verify --strict "$path"
        check_runtime "$path" || { echo "mac-app: $label helper is missing the hardened runtime flag" >&2; exit 1; }
    }
    sign_whisper_helper "$app/Contents/Helpers/whisper-cli" whisper-cli "${bundle_id}.whisper"
    sign_whisper_helper "$app/Contents/Helpers/whisper-server" whisper-server "${bundle_id}.whisper-server"
    # The hardened runtime protects the process that holds the user's grants and clipboard history
    # and is required for notarization; entitlements cover Apple events, Contacts, Reminders, and Location.
    codesign --force "$ts_flag" --sign "$identity" --options runtime --entitlements "$ent" "$app" >/dev/null 2>&1 || { echo "mac-app: codesign failed" >&2; exit 1; }
    codesign --verify --deep --strict "$app"
    rm -rf "$bite"
    mkdir -p "$bite"
    check_runtime "$app" || { echo "mac-app: the signature is missing the hardened runtime flag" >&2; exit 1; }
    check_entitlements "$app" "$ent" || { echo "mac-app: the signed entitlements do not match Flash.entitlements" >&2; exit 1; }
    app_dv="$(codesign -dv "$app" 2>&1 || true)"
    grep -qxF "Identifier=${bundle_id}" <<<"$app_dv" || { echo "mac-app: the code signature identifier is not ${bundle_id}" >&2; exit 1; }
    if [ "$is_adhoc" = 0 ]; then
        requirement="$(codesign -d -r- "$app" 2>/dev/null || true)"
        grep -qF "identifier \"${bundle_id}\"" <<<"$requirement" || { echo "mac-app: the designated requirement does not name ${bundle_id}" >&2; exit 1; }
        grep -qF 'anchor apple generic' <<<"$requirement" || { echo "mac-app: the designated requirement is not anchored to Apple" >&2; exit 1; }
        team="$(codesign -dv "$app" 2>&1 | sed -n 's/^TeamIdentifier=//p')"
        { [ -n "$team" ] && [ "$team" != "not set" ]; } || { echo "mac-app: the signature has no team identifier" >&2; exit 1; }
        if [ -n "$team_filter" ] && [ "$team" != "$team_filter" ]; then
            echo "mac-app: the signature team identifier does not match FLASH_SIGN_TEAM" >&2
            exit 1
        fi
    fi
    # Both checks must bite on a bare scratch copy of the executable.
    cp "$app/Contents/MacOS/Flash" "$bite/no-runtime"
    codesign --force --timestamp=none --sign "$identity" "$bite/no-runtime" >/dev/null 2>&1
    if check_runtime "$bite/no-runtime"; then
        echo "mac-app: the runtime check did not catch a signature without --options runtime" >&2
        exit 1
    fi
    cp "$app/Contents/MacOS/Flash" "$bite/extra-ent"
    cp "$ent" "$bite/extra.entitlements"
    /usr/libexec/PlistBuddy -c "Add :com.apple.security.cs.allow-jit bool true" "$bite/extra.entitlements" >/dev/null
    codesign --force --timestamp=none --sign "$identity" --options runtime --entitlements "$bite/extra.entitlements" "$bite/extra-ent" >/dev/null 2>&1
    if check_entitlements "$bite/extra-ent" "$ent"; then
        echo "mac-app: the entitlement check did not catch an extra entitlement" >&2
        exit 1
    fi
    ent_keys="$(plist_entries "$ent" | awk -F' = ' '{ print $1 }' | tr '\n' ' ' | sed 's/ $//')"
    if [ "$is_adhoc" = 1 ]; then
        echo "mac-app: signed (ad-hoc) with the hardened runtime and the entitlements $ent_keys"
    elif [ "${FLASH_SIGN_TIMESTAMP:-0}" = "1" ]; then
        echo "mac-app: signed (Developer ID, timestamped) with the hardened runtime and the entitlements $ent_keys; designated requirement and team identifier checked"
    else
        echo "mac-app: signed (Apple Development) with the hardened runtime and the entitlements $ent_keys; designated requirement and team identifier checked"
    fi

# Packages the signed Flash.app into a compressed, signed macOS arm64 DMG ready for notarization.
mac-dmg:
    #!/usr/bin/env bash
    set -euo pipefail
    export FLASH_SIGN_TIMESTAMP=1
    just mac-whisper-helper
    export FLASH_REQUIRE_WHISPER_HELPER=1
    just mac-app
    channel="${FLASH_RELEASE_CHANNEL:-stable}"
    app="{{mac_app}}"
    version="${FLASH_RELEASE_TAG:-v$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$app/Contents/Info.plist")}"
    out_dir="{{cargo_target}}/dist"
    mkdir -p "$out_dir"
    dmg="$out_dir/Flash-${version}-macos-arm64.dmg"
    bash "{{mac_pkg}}/Bundle/package-dmg.sh" "$app" "$dmg" "$channel" "$version"
    identity="${FLASH_SIGN_IDENTITY:-}"
    if [ -n "$identity" ] && [ "$identity" != "-" ]; then
        codesign --force --timestamp --sign "$identity" "$dmg" >/dev/null 2>&1 || { echo "mac-dmg: codesign failed for DMG" >&2; exit 1; }
        codesign --verify --strict "$dmg"
    fi
    shasum -a 256 "$dmg"
    echo "mac-dmg: built $dmg"

# Lean real-OS scenarios (~2-3 minutes): Carbon hotkeys, CGEventTap, Turkish F layout, TextEdit/Finder/
# Quick Look/AX IPC, live signing/Automation probes, latency budgets, and pixel design checks.
mac-ui-os: mac-app
    #!/usr/bin/env bash
    set -euo pipefail
    started=$SECONDS
    echo "mac-ui-os: do not type or click for about 2-3 minutes; the keyboard layout and the clipboard change briefly and are restored, Finder and a Quick Look window open briefly. If this run is killed, your clipboard from before the run may be lost (the layout is restored by the next run)"
    [ -z "${FLASH_UI_STEPS_ONLY:-}" ] || { echo "mac-ui-os: FLASH_UI_STEPS_ONLY is a working switch; unset it" >&2; exit 1; }
    count="{{cargo_target}}/mac-ui-os-count"
    rm -f "$count"
    shots="{{cargo_target}}/mac-ui-shots/os-$(date +%Y%m%d-%H%M%S)"
    mkdir -p "$shots"
    swift build --package-path {{mac_pkg}} --build-tests
    trap 'swift test --package-path {{mac_pkg}} --skip-build --filter LayoutRestoreTests.restoreLayout >/dev/null 2>&1 || true' EXIT
    just _wait-for-quiet mac-ui-os
    steps_csv="$(printf '%s' "{{mac_ui_os_steps}}" | tr ' ' ',')"
    rc=0
    FLASH_UI_APP="$(pwd)/{{mac_app}}" FLASH_UI_COUNT_FILE="$count" FLASH_UI_SHOTS="$shots" \
        FLASH_UI_STEPS_ONLY="$steps_csv" \
        swift test --package-path {{mac_pkg}} --skip-build --filter FlashUITests || rc=$?
    got="$({ cut -d' ' -f1 "$count" 2>/dev/null || true; } | tr '\n' ' ' | sed 's/ $//')"
    if [ "$got" != "{{mac_ui_os_steps}}" ]; then
        echo "mac-ui-os: the steps that passed were '$got'" >&2
        echo "mac-ui-os: expected '{{mac_ui_os_steps}}'" >&2
        exit 1
    fi
    grep -E '^(shortcut_to_window_within_budget|idle_cost_within_budget|paste_into_textedit|cold_first_show_with_pins_within_budget|paste_key_follows_turkish_f_layout|launcher_matches_design|selected_text_show_latency) ' "$count" || true
    [ "$rc" -eq 0 ] || { echo "mac-ui-os: swift test failed with $rc" >&2; exit "$rc"; }
    echo "mac-ui-os: all $(wc -w <<<"{{mac_ui_os_steps}}" | tr -d ' ') steps passed in $((SECONDS - started)) s; screenshots in $shots"

# The full real-app scenarios (127 steps, release/manual): they take over the keyboard, mouse and screen.
mac-ui-test: mac-app
    #!/usr/bin/env bash
    set -euo pipefail
    started=$SECONDS
    echo "mac-ui-test: do not type or click for about 19 minutes; the keyboard layout and the clipboard change briefly and are restored, Finder windows, System Settings and a Quick Look window open briefly. If this run is killed, your clipboard from before the run may be lost (the layout is restored by the next run)"
    # A run of some steps is a working run, never a gate result.
    [ -z "${FLASH_UI_STEPS_ONLY:-}" ] || { echo "mac-ui-test: FLASH_UI_STEPS_ONLY is a working switch; unset it" >&2; exit 1; }
    count="{{cargo_target}}/mac-ui-count"
    rm -f "$count"
    # The launcher's look steps capture the panel here for review.
    shots="{{cargo_target}}/mac-ui-shots/$(date +%Y%m%d-%H%M%S)"
    mkdir -p "$shots"
    # The test bundle is compiled first, so its compile is not part of the load the wait below sees.
    swift build --package-path {{mac_pkg}} --build-tests
    # A run that dies inside the layout step leaves Turkish F selected: the trap puts the layout back
    # from the state file the switcher writes first (it does nothing without one).
    trap 'swift test --package-path {{mac_pkg}} --skip-build --filter LayoutRestoreTests.restoreLayout >/dev/null 2>&1 || true' EXIT
    just _wait-for-quiet mac-ui-test
    rc=0
    FLASH_UI_APP="$(pwd)/{{mac_app}}" FLASH_UI_COUNT_FILE="$count" FLASH_UI_SHOTS="$shots" \
        swift test --package-path {{mac_pkg}} --skip-build --filter FlashUITests || rc=$?
    # Each step appends its name when it passes, so a skipped or stopped suite fails here.
    got="$({ cut -d' ' -f1 "$count" 2>/dev/null || true; } | tr '\n' ' ' | sed 's/ $//')"
    if [ "$got" != "{{mac_ui_steps}}" ]; then
        echo "mac-ui-test: the steps that passed were '$got'" >&2
        echo "mac-ui-test: expected '{{mac_ui_steps}}'" >&2
        exit 1
    fi
    grep -o 'conflict outcome=[12]' "$count" || true
    grep -E '^(paste_into_textedit|whats_new_row_after_update|settings_window_opens_and_closes|cold_first_show_with_pins_within_budget) ' "$count" || true
    grep -E '^(access_granted_without_a_second_prompt|snippet_editor_adds_snippets_and_the_tap_gets_keys|snippet_types_into_textedit|snippet_pastes_multiline_and_restores_clipboard|paste_key_follows_turkish_f_layout|dead_key_and_marked_text|user_types_during_expansion|secure_input_pauses_snippets|copy_enters_history_and_pasteboard_access|onboarding_sheet_and_deep_link|idle_watchers_on_vs_off|expand_switch_removes_the_tap|long_snippet_always_pastes|welcome_window_first_launch|typing_cost|copy_cost|expansion_latency|memory_after_100_copies_and_100_expansions) ' "$count" || true
    grep -E '^(search_files_row_enters_the_scope|first_scan_progress_and_ready|files_scope_finds_by_fuzzy_name|root_shows_files_from_three_chars|enter_opens_a_folder_in_finder|cmd_enter_reveals_in_finder|quick_look_opens_follows_and_closes|command_k_lists_file_actions_and_copies_path|live_changes_reach_the_index|restart_resumes_from_history|full_disk_access_step_in_welcome|files_latency|files_idle_on_vs_off|scan_memory_and_search_growth|launcher_matches_design) ' "$count" || true
    [ "$rc" -eq 0 ] || { echo "mac-ui-test: swift test failed with $rc" >&2; exit "$rc"; }
    echo "mac-ui-test: all $(wc -w <<<"{{mac_ui_steps}}" | tr -d ' ') steps passed in $((SECONDS - started)) s; screenshots in $shots"

# Not part of just check: it runs once before each milestone merge and says how Flash feels on a
# busy Mac, which an idle number cannot. It takes over the keyboard and screen for about two
# minutes, like mac-ui-test.
# Shortcut-to-frame under background load (CPU, CPU and memory, disk), held to a budget: warm
# median at most 50 ms and p95 at most 60 ms in every phase.
mac-ui-load: mac-app
    #!/usr/bin/env bash
    set -euo pipefail
    report="${FLASH_UI_LOAD_REPORT:-{{cargo_target}}/mac-ui-load.txt}"
    work="${FLASH_UI_LOAD_DIR:-{{cargo_target}}/mac-ui-load}"
    rm -f "$report"
    mkdir -p "$work"
    swift build --package-path {{mac_pkg}} --build-tests
    just _wait-for-quiet mac-ui-load
    rc=0
    FLASH_UI_APP="$(pwd)/{{mac_app}}" FLASH_UI_LOAD_REPORT="$report" FLASH_UI_LOAD_DIR="$work" \
        swift test --package-path {{mac_pkg}} --skip-build --filter ShowUnderLoad || rc=$?
    rm -rf "$work"
    grep -E '^(idle|cpu|memory|disk) first_ms=' "$report" || true
    grep -E '^over budget ' "$report" || true
    # A skipped suite or a mistyped phase list measures nothing and must not pass as in budget.
    for phase in ${FLASH_UI_LOAD_PHASES:-idle cpu memory disk}; do
        grep -qE "^$phase first_ms=" "$report" 2>/dev/null || { echo "mac-ui-load: no numbers for phase $phase" >&2; exit 1; }
    done
    [ "$rc" -eq 0 ] || { echo "mac-ui-load: failed with $rc (over budget or a test failure)" >&2; exit "$rc"; }
    echo "mac-ui-load: every phase within the budget (median <= 50 ms, p95 <= 60 ms)"

# Waits up to two minutes for the 1-minute load average to fall under 3, as the benches do: a
# measurement right after the compile-heavy gates reads their leftover load (compiles, Spotlight
# indexing new build output), not the code.
_wait-for-quiet who:
    #!/usr/bin/env bash
    set -euo pipefail
    if command -v sysctl >/dev/null && sysctl -n vm.loadavg >/dev/null 2>&1; then
        for _ in $(seq 1 24); do
            load="$(sysctl -n vm.loadavg | awk '{print $2}')"
            if awk -v l="$load" 'BEGIN { exit !(l < 3.0) }'; then break; fi
            sleep 5
        done
        echo "{{who}}: load average $(sysctl -n vm.loadavg | awk '{print $2}') at the first sample"
    fi


# The gate runs it early, beside the other light gates: its MSBuild nodes would otherwise stay
# alive through the timing-sensitive gates after it, and after a failed run.
dotnet-format-check:
    "{{dotnet}}" format apps/windows/flash.slnx --verify-no-changes
    "{{dotnet}}" build-server shutdown >/dev/null

# Runs from apps/windows so its global.json selects Microsoft.Testing.Platform (xUnit v3 on the .NET 10 SDK).
dotnet-test:
    cd core && cargo build {{ffi_release_args}}
    cd apps/windows && "{{dotnet}}" test --solution flash.slnx -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/"
    # MSBuild and compiler server nodes stay alive after the run and kept the CPU busy enough to
    # push calc/eval_mix 27% over its baseline in the benches that follow.
    "{{dotnet}}" build-server shutdown >/dev/null

# The Windows app's recipes. The app lives in its own solution (Flash.App.slnx): a WinUI project
# cannot build on the Mac, where the shared dotnet gates run flash.slnx.

# The release core library for this machine, which the Windows tests and the app package load.
win-ffi:
    cd core && cargo build {{ffi_release_args}}

# The Windows logic tests (no window).
win-test: win-ffi
    cd apps/windows && "{{dotnet}}" test --project Flash.Kit.Tests -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/"
    "{{dotnet}}" build-server shutdown >/dev/null

win-format-check:
    "{{dotnet}}" format apps/windows/Flash.App.slnx --verify-no-changes
    "{{dotnet}}" build-server shutdown >/dev/null

# Renders the MSIX logos, tray icons and the XAML mark from design/icon and copies them into the app.
# The copies are committed; `win-app` fails when they differ from a fresh render.
win-assets:
    node design/icon/gen-svg.js >/dev/null
    node design/icon/build.js
    rm -rf apps/windows/Flash.App/Assets
    mkdir -p apps/windows/Flash.App/Assets apps/windows/Flash.App/Look
    cp design/icon/out/windows/* apps/windows/Flash.App/Assets/
    cp design/icon/out/FlashMark.xaml apps/windows/Flash.App/Look/

# Checked before the release build that heavy Windows recipes start with, so nothing heavy runs
# outside the lock.
_win-lock-held:
    @[ -d "{{bench_lock}}" ] || { echo "a heavy job: take the lock first (mkdir \"{{bench_lock}}\"), run it, then remove the lock" >&2; exit 1; }

# Builds the NativeAOT MSIX, checks the package and registers its layout in Developer Mode. A heavy
# job: it refuses to run unless the shared lock is held. It never takes the lock itself, because the
# gate that calls it already runs inside it and a second mkdir would fail. FLASH_VCVARS names
# vcvars64.bat on a machine where the AOT linker cannot find the build tools by itself.
win-app: _win-lock-held win-ffi
    #!/usr/bin/env bash
    set -euo pipefail
    started=$SECONDS
    cd core
    cargo build {{win_helpers_args}}
    cd ..
    app=apps/windows/Flash.App
    fail() { echo "win-app: $1" >&2; exit 1; }
    # A running Flash uses the registered layout, which this recipe replaces: refuse before touching it.
    running="$(powershell.exe -NoProfile -Command "@(Get-Process -Name Flash -ErrorAction SilentlyContinue | Where-Object { \$_.Path -like '*\\Flash.App\\bin\\layout\\*' }).Count" | tr -d '\r')"
    [ "$running" = 0 ] || fail "quit Flash (tray, Quit Flash) and rerun"
    # The committed icon copies must be what design/icon renders now (resvg output is byte-stable).
    # StoreIcons are plugin artwork the store ships as-is, not rendered from design/icon.
    node design/icon/gen-svg.js >/dev/null
    node design/icon/build.js >/dev/null
    diff -rq -x StoreIcons design/icon/out/windows "$app/Assets" >/dev/null && cmp -s design/icon/out/FlashMark.xaml "$app/Look/FlashMark.xaml" \
        || fail "Flash.App/Assets or Look/FlashMark.xaml differ from design/icon; run 'just win-assets'"
    native="{{cargo_target}}/{{host_target}}/release/"
    rm -rf "$app/bin/AppPackages" "$app/bin/layout"
    publish=(publish "$app/Flash.App.csproj" -c Release -r win-x64 -p:Platform=x64 -p:GenerateAppxPackageOnBuild=true "-p:FlashNativeDir=$native")
    if [ -n "${FLASH_VCVARS:-}" ]; then
        # Through a script file: cmd does not take quoted paths from bash's command line intact.
        script="{{cargo_target}}/win-publish.cmd"
        printf '@call "%s" >nul\r\n@"%s" %s -p:IlcUseEnvironmentalTools=true\r\n' "$FLASH_VCVARS" "$(cygpath -w "{{dotnet}}")" "${publish[*]}" >"$script"
        cmd //c "$(cygpath -w "$script")"
    else
        "{{dotnet}}" "${publish[@]}"
    fi
    "{{dotnet}}" build-server shutdown >/dev/null
    floor=1.7.261102100
    tools="$(grep -o '"Microsoft.Windows.SDK.BuildTools.MSIX/[0-9.]*"' "$app/obj/project.assets.json" | head -1 | tr -d '"' | cut -d/ -f2)"
    [ -n "$tools" ] || fail "Microsoft.Windows.SDK.BuildTools.MSIX is not restored"
    [ "$(printf '%s\n%s\n' "$floor" "$tools" | sort -V | head -1)" = "$floor" ] || fail "Microsoft.Windows.SDK.BuildTools.MSIX $tools is below $floor"
    msix="$(find "$app/bin/AppPackages" -name 'Flash.App_*_x64.msix' | head -1)"
    [ -n "$msix" ] || fail "no .msix was written"
    layout="$app/bin/layout"
    mkdir -p "$layout"
    unzip -q "$msix" -d "$layout"
    manifest="$layout/AppxManifest.xml"
    version="$(sed -n 's/^version = "\(.*\)"/\1/p' core/Cargo.toml | head -1).0"
    has() { grep -qF -- "$1" "$manifest" || fail "AppxManifest.xml: $2"; }
    has 'Identity Name="FlashLauncher.FlashLauncher"' "Identity Name is not FlashLauncher.FlashLauncher"
    has "Version=\"$version\"" "Identity Version is not $version"
    has '<DisplayName>Flash Launcher</DisplayName>' "DisplayName is not Flash Launcher"
    has 'DisplayName="Flash Launcher"' "VisualElements DisplayName is not Flash Launcher"
    has 'Application Id="Flash"' "Application Id is not Flash"
    has 'uap10:RuntimeBehavior="packagedClassicApp"' "the full-trust form is missing"
    has 'uap10:TrustLevel="mediumIL"' "the full-trust form is missing"
    has 'Capability Name="runFullTrust"' "the runFullTrust capability is missing"
    # Launch at login is the user's choice: the package carries one startup task and it starts off.
    [ "$(grep -c 'Category="windows.startupTask"' "$manifest")" = 1 ] || fail "AppxManifest.xml: not exactly one windows.startupTask extension"
    has 'TaskId="FlashStartup" Enabled="false"' "the startup task is not FlashStartup with Enabled=\"false\""
    # flash:// search and item links open through one protocol handler.
    [ "$(grep -c 'Category="windows.protocol"' "$manifest")" = 1 ] || fail "AppxManifest.xml: not exactly one windows.protocol extension"
    has '<uap:Protocol Name="flash">' "the protocol handler is not flash"
    # Nothing else is declared: startupTask and protocol are the two extensions, runFullTrust the one capability.
    # Counted over the manifest as one line, so an element name followed by a line break counts too.
    [ "$(tr '\r\n' '  ' <"$manifest" | grep -oE '<([A-Za-z0-9]+:)?Extension\b' | wc -l)" = 2 ] || fail "AppxManifest.xml: unexpected Extensions entries"
    [ "$(tr '\r\n' '  ' <"$manifest" | grep -oE '<([A-Za-z0-9]+:)?(Device)?Capability\b' | wc -l)" = 1 ] || fail "AppxManifest.xml: a capability other than runFullTrust"
    has 'TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.22000.0"' "TargetDeviceFamily is not Windows.Desktop 10.0.22000.0"
    # Every logo the manifest names exists, at least as one of its scale or size variants.
    for logo in $(grep -oE '(Logo="|<Logo>)[^"<]+' "$manifest" | sed -E 's/^(Logo="|<Logo>)//' | tr '\\' '/'); do
        stem="$(basename "$logo" .png)"
        ls "$layout/$(dirname "$logo")" | grep -q "^$stem\." || fail "logo $logo is not in the layout"
    done
    # What's New shows the change log's section for this release; with none, the one placeholder line
    # that never raises the What's-new row.
    release="${version%.0}"
    notes="No release notes for this build."
    if [ -f CHANGELOG.md ]; then
        section="$(awk -v v="$release" '/^## / { if (on) exit; if ($2 == v) on = 1 } on' CHANGELOG.md)"
        [ -z "$section" ] || notes="$section"
    fi
    printf '%s\n' "$notes" >"$layout/WhatsNew.md"
    [ -s "$layout/WhatsNew.md" ] || fail "WhatsNew.md is not in the layout"
    [ -f "$layout/resources.pri" ] || fail "resources.pri is not in the layout"
    [ -f "$layout/flash_ffi.dll" ] || fail "flash_ffi.dll is not in the layout"
    [ -f "$layout/Flash.exe" ] || fail "Flash.exe is not in the layout"
    [ -f "$layout/helpers/flash.exe" ] || fail "helpers/flash.exe is not in the layout"
    [ -f "$layout/helpers/flash-box.exe" ] || fail "helpers/flash-box.exe is not in the layout"
    [ -f "$layout/helpers/flash-shell.exe" ] || fail "helpers/flash-shell.exe is not in the layout"
    [ ! -f "$layout/Flash.dll" ] || fail "Flash.exe is not a native image (Flash.dll is beside it)"
    # The framework is inside the package (self-contained), so no runtime package is required here.
    # Never -ForceApplicationShutdown: it would also stop other apps that use the package's dependencies.
    win_manifest="$(cygpath -w "$(pwd)/$manifest")"
    # Developer Mode refuses a changed manifest at the same version (0x80073CFB, or 0x80073CF9 when
    # adding a new Application entry) while the package is registered. The registration is a
    # loose-file one, so it is removed with -PreserveApplicationData (config, database and logs
    # stay) and registered again.
    powershell.exe -NoProfile -Command "\$ErrorActionPreference = 'Stop'; if (Get-Process -Name Flash -ErrorAction SilentlyContinue | Where-Object { \$_.Path -like '*\\Flash.App\\bin\\layout\\*' }) { throw 'quit Flash (tray, Quit Flash) and rerun' }; try { Add-AppxPackage -Register '$win_manifest' } catch { if (\$_.Exception.HResult -ne 0x80073CFB -and \$_.Exception.HResult -ne 0x80073CF9 -and \$_.Exception.Message -notmatch '0x80073CF[B9]') { throw }; \$old = Get-AppxPackage FlashLauncher.Flash; if (-not \$old.IsDevelopmentMode) { throw 'the installed Flash is not a development registration; not removing it' }; Write-Output \"win-app: the manifest changed at the same version; registering again with the app data kept\"; Remove-AppxPackage -Package \$old.PackageFullName -PreserveApplicationData; Add-AppxPackage -Register '$win_manifest' }"
    family="$(powershell.exe -NoProfile -Command "(Get-AppxPackage FlashLauncher.Flash).PackageFamilyName" | tr -d '\r')"
    echo "win-app: registered $family!Flash in $((SECONDS - started)) s"

# The steps the Windows real-app driver records as they pass, in the fixed order it runs them;
# win-ui-test compares the record with this list, so a step that failed, was skipped or ran out of
# order fails.
win_ui_steps := "shortcut_to_window_within_budget hotkey_opens_panel_with_focus escape_hides_and_focus_returns typing_updates_rows idle_cost_within_budget memory_stable_after_50_cycles machine_rescan_budget package_read_matches_apps_folder enter_opens_apps panel_shows_over_full_screen_app hotkey_conflict_outcome second_launch_brings_panel_forward panel_shows_over_start_menu tray_menu_items_and_order tray_icon_returns_after_taskbar_created look_matches_tokens shortcut_to_window_with_empty_state system_commands_route_to_runner enter_on_calculator_copies enter_on_quicklink_opens_url ctrl_k_panel_runs_the_selected_action clipboard_history_lists_the_calculator_copy whats_new_row_after_update settings_window_opens_and_closes recorder_changes_launcher_hotkey command_hotkey_runs_command paste_into_test_window copy_enters_history_and_marked_copies_are_skipped ignored_app_copy_is_not_recorded enter_pastes_clip_and_ctrl_enter_copies snippet_editor_adds_snippets_and_the_watcher_starts snippet_pastes_and_restores_clipboard password_field_never_expands user_types_during_expansion last_snippet_removed_stops_the_watcher welcome_window_first_launch login_switch_uses_the_fake idle_watchers_on_vs_off typing_cost copy_cost expansion_latency memory_after_100_copies_and_100_expansions new_surfaces_look_matches_tokens files_first_scan_indexes_the_fixture created_file_becomes_searchable renamed_file_follows removed_file_disappears folder_moved_in_is_indexed_whole new_top_level_folder_gets_watched overflow_rescans_the_child junction_and_skipped_folders_stay_out long_paths_follow_changes restart_finds_changes_made_while_closed settings_roots_change_rescans skip_list_change_applies deleted_and_recreated_child_is_watched_again enter_opens_a_folder_row ctrl_enter_reveals_a_file_row first_index_of_the_fixture_within_budget change_latency_within_budget idle_file_watchers_on_vs_off files_page_look_matches_tokens"

# The 18 OS-only real-app steps (hooks, focus, DWM, tray, clipboard/SendInput, UIA, MSIX budgets)
# run by `just win-ui-os`; pure in-app flows run headlessly in Flash.Kit.Tests.
win_ui_os_steps := "shortcut_to_window_within_budget hotkey_opens_panel_with_focus escape_hides_and_focus_returns idle_cost_within_budget memory_stable_after_50_cycles machine_rescan_budget package_read_matches_apps_folder enter_opens_apps panel_shows_over_full_screen_app hotkey_conflict_outcome second_launch_brings_panel_forward tray_menu_items_and_order look_matches_tokens settings_window_opens_and_closes paste_into_test_window copy_enters_history_and_marked_copies_are_skipped password_field_never_expands files_first_scan_indexes_the_fixture"

# The steps that need a person at the PC, in the order win-ui-attended runs them.
win_ui_attended_steps := "hotkey_over_elevated_window tray_click_opens_panel tray_icon_returns_after_explorer_restart lock_is_detected look_in_high_contrast dead_keys_and_layout_switch paste_follows_the_layout paste_into_elevated_window_is_refused password_manager_copies_are_skipped flash_paste_stays_out_of_windows_history system_commands_live new_surfaces_in_high_contrast mica_follows_theme_and_transparency keys_behind_uac_and_elevated_windows usb_root_eject_with_watch cloud_folder_is_never_downloaded"

# The two working switches that run part of the suite: never in a gate.
_win-no-working-switches:
    @[ -z "${FLASH_UI_STEPS_UPTO:-}" ] || { echo "FLASH_UI_STEPS_UPTO is set: a working prefix run is never a gate result; unset it" >&2; exit 1; }
    @[ -z "${FLASH_UI_STEPS_ONLY:-}" ] || { echo "FLASH_UI_STEPS_ONLY is set: a working run of some steps is never a gate result; unset it" >&2; exit 1; }

# The app id of the registered development package.
_win-aumid:
    @family="$(powershell.exe -NoProfile -Command "(Get-AppxPackage FlashLauncher.Flash).PackageFamilyName" | tr -d '\r')"; [ -n "$family" ] || { echo "the Flash package is not registered; run 'just win-app'" >&2; exit 1; }; echo "$family!Flash"

# Screenshots of each state go to target/win-ui-shots/<run>/ for review.
# The real-app scenarios on Windows: they take over the keyboard, mouse and screen.
win-ui-test: win-app
    #!/usr/bin/env bash
    set -euo pipefail
    started=$SECONDS
    [ -z "${FLASH_UI_STEPS_ONLY:-}" ] || { echo "win-ui-test: FLASH_UI_STEPS_ONLY is a working switch; unset it" >&2; exit 1; }
    count="{{cargo_target}}/win-ui-count"
    rm -f "$count"
    shots="{{cargo_target}}/win-ui-shots/$(date +%Y%m%d-%H%M%S)"
    aumid="$("{{just_executable()}}" --justfile "{{justfile()}}" _win-aumid)"
    # The test project is built first, so its compile is not part of the load the preflight waits out.
    (cd apps/windows && "{{dotnet}}" build Flash.UiTests -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/" >/dev/null)
    # The login task is the user's: its state is read before and after the run, and a run that leaves
    # it on when it was not on before fails and says so.
    startup_state() {
        local out="{{cargo_target}}/win-ui-startup-state"
        rm -f "$out"
        (cd apps/windows && FLASH_UI_PROBE=startup-state FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
            FLASH_UI_PROBE_OUT="$(cygpath -w "$out")" "{{dotnet}}" test --project Flash.UiTests --no-build -- --filter-class Flash.UiTests.ProbeScenarios >"$out.log" 2>&1) \
            || { echo "$1: the login task's state could not be read (log $out.log):" >&2; grep -E "failed |Failure|Exception|Assert" "$out.log" | head -6 >&2; return 1; }
        tr -d '\r\n' <"$out"
    }
    login_left_on() {
        local after
        after="$(startup_state "$1")" || return 1
        if [ "$after" = 2 ] && [ "$login_before" != 2 ]; then
            echo "$1: Open Flash at login was left on (state $login_before before the run); turn it off in Settings, Apps, Startup" >&2
            return 1
        fi
    }
    login_before="$(startup_state win-ui-test)"
    echo "win-ui-test: do not type, click or copy for about 10 minutes: the steps write the clipboard (your clipboard is saved first and put back at the end)."
    echo "win-ui-test: with Windows clipboard history on, the test copies also enter the local Win+V history; the suite's own test copies never sync to the cloud clipboard, but the copies Flash makes when a step asks it to copy are unmarked, as a user's copy is, and sync when cloud sync is on."
    rc=0
    (cd apps/windows && FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
        FLASH_UI_COUNT_FILE="$(cygpath -w "$count")" FLASH_UI_SHOTS="$(cygpath -w "$shots")" \
        "{{dotnet}}" test --project Flash.UiTests --no-build) || rc=$?
    login_left_on win-ui-test
    "{{dotnet}}" build-server shutdown >/dev/null
    # Each step appends its name when it passes, so a skipped or stopped suite fails here, before the
    # exit code is read: zero steps never pass.
    got="$({ cut -d' ' -f1 "$count" 2>/dev/null || true; } | tr '\n' ' ' | sed 's/ $//')"
    expected="{{win_ui_steps}}"
    upto="${FLASH_UI_STEPS_UPTO:-}"
    if [ -n "$upto" ]; then
        case " $expected " in *" $upto "*) ;; *) echo "win-ui-test: FLASH_UI_STEPS_UPTO names no step: $upto" >&2; exit 1 ;; esac
        prefix=""
        for step in $expected; do
            prefix="${prefix:+$prefix }$step"
            [ "$step" != "$upto" ] || break
        done
        expected="$prefix"
    fi
    if [ "$got" != "$expected" ]; then
        echo "win-ui-test: the steps that passed were '$got'" >&2
        echo "win-ui-test: expected '$expected'" >&2
        exit 1
    fi
    # Every step's numbers (the budgets' measurements and the recorded outcomes of steps 11 and 13,
    # hotkey_conflict_outcome and panel_shows_over_start_menu).
    cat "$count"
    [ "$rc" -eq 0 ] || { echo "win-ui-test: dotnet test failed with $rc" >&2; exit "$rc"; }
    if [ -n "$upto" ]; then
        echo "win-ui-test: prefix run: not a gate result"
    fi
    echo "win-ui-test: all $(wc -w <<<"$expected") steps passed in $((SECONDS - started)) s; screenshots in $shots"

# Fast OS-only real-app suite (18 steps: hooks, focus, DWM, tray, clipboard/SendInput, UIA, MSIX budgets).
# Pure in-app flows run headlessly in Flash.Kit.Tests (`just win-test`).
win-ui-os: win-app
    #!/usr/bin/env bash
    set -euo pipefail
    started=$SECONDS
    [ -z "${FLASH_UI_STEPS_ONLY:-}" ] || { echo "win-ui-os: FLASH_UI_STEPS_ONLY is a working switch; unset it" >&2; exit 1; }
    count="{{cargo_target}}/win-ui-os-count"
    rm -f "$count"
    shots="{{cargo_target}}/win-ui-shots/$(date +%Y%m%d-%H%M%S)-os"
    aumid="$("{{just_executable()}}" --justfile "{{justfile()}}" _win-aumid)"
    (cd apps/windows && "{{dotnet}}" build Flash.UiTests -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/" >/dev/null)
    echo "win-ui-os: do not type, click or copy for about 2 minutes (18 OS-only steps; clipboard is saved and restored)."
    rc=0
    (cd apps/windows && FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
        FLASH_UI_COUNT_FILE="$(cygpath -w "$count")" FLASH_UI_SHOTS="$(cygpath -w "$shots")" \
        FLASH_UI_STEPS_OS=1 "{{dotnet}}" test --project Flash.UiTests --no-build) || rc=$?
    "{{dotnet}}" build-server shutdown >/dev/null
    got="$({ cut -d' ' -f1 "$count" 2>/dev/null || true; } | tr '\n' ' ' | sed 's/ $//')"
    expected="{{win_ui_os_steps}}"
    if [ "$got" != "$expected" ]; then
        echo "win-ui-os: the steps that passed were '$got'" >&2
        echo "win-ui-os: expected '$expected'" >&2
        exit 1
    fi
    cat "$count"
    [ "$rc" -eq 0 ] || { echo "win-ui-os: dotnet test failed with $rc" >&2; exit "$rc"; }
    echo "win-ui-os: all $(wc -w <<<"$expected") OS steps passed in $((SECONDS - started)) s; screenshots in $shots"

# Not part of just check: run once before each milestone merge. It takes over the keyboard and screen
# for a few minutes. Budget: warm median at most 50 ms and p95 at most 60 ms in every phase.
# Shortcut-to-frame under background load: CPU, memory at the low-memory edge, a 1 GiB copy loop.
win-ui-load: win-app
    #!/usr/bin/env bash
    set -euo pipefail
    report="${FLASH_UI_LOAD_REPORT:-{{cargo_target}}/win-ui-load.txt}"
    work="${FLASH_UI_LOAD_DIR:-{{cargo_target}}/win-ui-load}"
    rm -f "$report"
    mkdir -p "$work"
    aumid="$("{{just_executable()}}" --justfile "{{justfile()}}" _win-aumid)"
    (cd apps/windows && "{{dotnet}}" build Flash.UiTests -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/" >/dev/null)
    # The login task is the user's: its state is read before and after the run, and a run that leaves
    # it on when it was not on before fails and says so.
    startup_state() {
        local out="{{cargo_target}}/win-ui-startup-state"
        rm -f "$out"
        (cd apps/windows && FLASH_UI_PROBE=startup-state FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
            FLASH_UI_PROBE_OUT="$(cygpath -w "$out")" "{{dotnet}}" test --project Flash.UiTests --no-build -- --filter-class Flash.UiTests.ProbeScenarios >"$out.log" 2>&1) \
            || { echo "$1: the login task's state could not be read (log $out.log):" >&2; grep -E "failed |Failure|Exception|Assert" "$out.log" | head -6 >&2; return 1; }
        tr -d '\r\n' <"$out"
    }
    login_left_on() {
        local after
        after="$(startup_state "$1")" || return 1
        if [ "$after" = 2 ] && [ "$login_before" != 2 ]; then
            echo "$1: Open Flash at login was left on (state $login_before before the run); turn it off in Settings, Apps, Startup" >&2
            return 1
        fi
    }
    login_before="$(startup_state win-ui-load)"
    echo "win-ui-load: do not type or click for about 4 minutes"
    rc=0
    (cd apps/windows && FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
        FLASH_UI_LOAD_REPORT="$(cygpath -w "$report")" FLASH_UI_LOAD_DIR="$(cygpath -w "$work")" \
        "{{dotnet}}" test --project Flash.UiTests --no-build) || rc=$?
    login_left_on win-ui-load
    "{{dotnet}}" build-server shutdown >/dev/null
    rm -rf "$work"
    grep -E '^(idle|cpu|memory|disk) first_ms=' "$report" || true
    grep -E '^over budget ' "$report" || true
    # A skipped suite or a mistyped phase list measures nothing and must not pass as in budget.
    for phase in ${FLASH_UI_LOAD_PHASES:-idle cpu memory disk}; do
        grep -qE "^$phase first_ms=" "$report" 2>/dev/null || { echo "win-ui-load: no numbers for phase $phase" >&2; exit 1; }
    done
    [ "$rc" -eq 0 ] || { echo "win-ui-load: failed with $rc (over budget or a test failure)" >&2; exit "$rc"; }
    # The working phase list measures only some phases, so its run can never stand as the merge proof.
    if [ -n "${FLASH_UI_LOAD_PHASES:-}" ]; then
        echo "win-ui-load: partial run (phases: $FLASH_UI_LOAD_PHASES): not a gate result" >&2
        exit 1
    fi
    echo "win-ui-load: every phase within the budget (median <= 50 ms, p95 <= 60 ms)"

# Not part of just check: run before each milestone merge. Each step's instruction is printed here;
# press Enter when it is done and the test measures.
# The real-app steps that need a person at the PC (UAC, lock, Explorer, a user switch, contrast).
win-ui-attended: win-app
    #!/usr/bin/env bash
    set -euo pipefail
    count="{{cargo_target}}/win-ui-attended-count"
    talk="{{cargo_target}}/win-ui-attended"
    shots="{{cargo_target}}/win-ui-shots/attended-$(date +%Y%m%d-%H%M%S)"
    rm -rf "$count" "$talk"
    mkdir -p "$talk"
    aumid="$("{{just_executable()}}" --justfile "{{justfile()}}" _win-aumid)"
    (cd apps/windows && "{{dotnet}}" build Flash.UiTests -p:FlashNativeDir="{{cargo_target}}/{{host_target}}/release/" >/dev/null)
    # The login task is the user's: its state is read before and after the run, and a run that leaves
    # it on when it was not on before fails and says so.
    startup_state() {
        local out="{{cargo_target}}/win-ui-startup-state"
        rm -f "$out"
        (cd apps/windows && FLASH_UI_PROBE=startup-state FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
            FLASH_UI_PROBE_OUT="$(cygpath -w "$out")" "{{dotnet}}" test --project Flash.UiTests --no-build -- --filter-class Flash.UiTests.ProbeScenarios >"$out.log" 2>&1) \
            || { echo "$1: the login task's state could not be read (log $out.log):" >&2; grep -E "failed |Failure|Exception|Assert" "$out.log" | head -6 >&2; return 1; }
        tr -d '\r\n' <"$out"
    }
    login_left_on() {
        local after
        after="$(startup_state "$1")" || return 1
        if [ "$after" = 2 ] && [ "$login_before" != 2 ]; then
            echo "$1: Open Flash at login was left on (state $login_before before the run); turn it off in Settings, Apps, Startup" >&2
            return 1
        fi
    }
    login_before="$(startup_state win-ui-attended)"
    (cd apps/windows && FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
        FLASH_UI_ATTENDED="$(cygpath -w "$talk")" FLASH_UI_COUNT_FILE="$(cygpath -w "$count")" FLASH_UI_SHOTS="$(cygpath -w "$shots")" \
        "{{dotnet}}" test --project Flash.UiTests --no-build) &
    tests=$!
    asked=""
    while kill -0 "$tests" 2>/dev/null; do
        step="$(cat "$talk/ask" 2>/dev/null || true)"
        if [ -n "$step" ] && [ "$step" != "$asked" ] && [ "$step" != done ]; then
            asked="$step"
            # The first four are watched from the moment Enter is pressed, so Enter comes first; the
            # last two are set up first and measured after Enter.
            first=1
            case "$step" in
                hotkey_over_elevated_window) say="after Enter a UAC prompt for a small console window appears: answer it yourself, click into that window, then press Alt+Space (within 2 minutes)." ;;
                tray_click_opens_panel) say="after Enter click Flash's icon in the notification area, opening the overflow with the ^ arrow if it is there (within 2 minutes)." ;;
                tray_icon_returns_after_explorer_restart) say="after Enter open Task Manager, select Windows Explorer and choose Restart (within 3 minutes)." ;;
                lock_is_detected) say="after Enter press Win+L, wait 5 seconds, then unlock (within 3 minutes); then do not type or click." ;;
                switch_user_and_back) say="after Enter open Start, click your picture, choose Switch user, then sign in to this same account again (within 3 minutes); then do not type or click." ;;
                look_in_high_contrast) first=0; say="turn a contrast theme on (Settings, Accessibility, Contrast themes), then press Enter and do not type or click; turn it off again when the recipe ends." ;;
                startup_task_starts_flash_at_sign_in) first=0; say="open Flash's settings (tray icon, Settings...), General, turn Open Flash at login on; sign out (Start, your picture, Sign out), sign in, wait 10 seconds; check the tray icon is there and no Flash window is open; then turn Open Flash at login off again and press Enter." ;;
                dead_keys_and_layout_switch) first=0; say="add the keyboards United States-International, Turkish Q and Turkish F (Settings, Time and language, Language and region, English (United States), Language options, Add a keyboard), then press Enter; press Win+Space when the recipe asks." ;;
                paste_follows_the_layout) first=0; say="keep the three keyboards; press Enter, then Win+Space when the recipe asks; remove the three keyboards when the recipe ends." ;;
                paste_into_elevated_window_is_refused) say="after Enter answer Yes on the UAC prompt for the recipe's own small window; Flash must say it cannot paste into apps running as administrator." ;;
                password_manager_copies_are_skipped) first=0; say="only with a password manager you already have: copy a test entry's password (never a real one), then press Enter; with KeePass, wait 15 seconds after the recipe's expansion and check the clipboard is empty." ;;
                flash_paste_stays_out_of_windows_history) first=0; say="only if Clipboard history is on (Settings, System, Clipboard): after the recipe's expansion press Win+V, note whether the expansion text is listed (it must not be), close it and press Enter." ;;
                system_commands_live) first=0; say="save your work first. The recipe starts Flash normally on your own data. From the launcher run Turn Off Display, Start Screen Saver, Lock, Eject All Disks (USB stick in), Empty Recycle Bin (answer No unless it may really be emptied), Sleep, then Sign Out; note per command: worked, prompt text, status line; press Enter." ;;
                new_surfaces_in_high_contrast) first=0; say="turn a contrast theme on (Settings, Accessibility, Contrast themes), press Enter and do not type or click; turn it off when the recipe ends." ;;
                mica_follows_theme_and_transparency) first=0; say="switch light and dark and turn Transparency effects off and on (Settings, Personalization, Colors) at each prompt, pressing Enter after each change." ;;
                keys_behind_uac_and_elevated_windows) say="after Enter answer Yes on the UAC prompt, type the keyword the recipe shows into its elevated window, then into the next UAC prompt's field and press Cancel; nothing may expand." ;;
                *) say="unknown step $step" ;;
            esac
            echo "win-ui-attended: $step: $say"
            if [ "$first" = 1 ]; then
                read -r -p "win-ui-attended: press Enter to start this step " _ </dev/tty
            else
                read -r -p "win-ui-attended: press Enter when it is done " _ </dev/tty
            fi
            : >"$talk/go-$step"
        fi
        sleep 0.2
    done
    rc=0
    wait "$tests" || rc=$?
    login_left_on win-ui-attended
    "{{dotnet}}" build-server shutdown >/dev/null
    rm -rf "$talk"
    got="$({ cut -d' ' -f1 "$count" 2>/dev/null || true; } | tr '\n' ' ' | sed 's/ $//')"
    if [ "$got" != "{{win_ui_attended_steps}}" ]; then
        echo "win-ui-attended: the steps that passed were '$got'" >&2
        echo "win-ui-attended: expected '{{win_ui_attended_steps}}'" >&2
        exit 1
    fi
    cat "$count"
    [ "$rc" -eq 0 ] || { echo "win-ui-attended: dotnet test failed with $rc" >&2; exit "$rc"; }
    echo "win-ui-attended: all $(wc -w <<<"{{win_ui_attended_steps}}") steps passed; screenshots in $shots"

# The steps win-ui-system runs, in order.
win_ui_system_steps := "theme_follows_a_live_switch package_update_within_budget"

# Not part of just check: it switches the system's light/dark mode while Flash runs and sets the
# mode it found back when it ends, also on failure, and registers, updates and removes a test
# package (FlashTest.PackageEvents, a manifest with no files, registered from a folder in development
# mode, no admin rights), removing it again when it ends. It takes over the keyboard and screen for
# about a minute.
# The real-app steps that need another system state: a live light/dark switch and real package events.
win-ui-system: win-app
    #!/usr/bin/env bash
    set -euo pipefail
    count="{{cargo_target}}/win-ui-system-count"
    talk="{{cargo_target}}/win-ui-system"
    shots="{{cargo_target}}/win-ui-shots/system-$(date +%Y%m%d-%H%M%S)"
    switch="{{cargo_target}}/win-theme.ps1"
    rm -rf "$count" "$talk"
    mkdir -p "$talk"
    # Writes both mode values and tells running apps, as the Settings page does when the mode changes.
    cat >"$switch" <<'EOF'
    param([int]$Apps, [int]$System)
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    Set-ItemProperty -Path $key -Name AppsUseLightTheme -Value $Apps -Type DWord
    Set-ItemProperty -Path $key -Name SystemUsesLightTheme -Value $System -Type DWord
    Add-Type -Namespace FlashTest -Name Broadcast -MemberDefinition '[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] public static extern System.IntPtr SendMessageTimeout(System.IntPtr hWnd, uint msg, System.UIntPtr wParam, string lParam, uint flags, uint timeout, out System.UIntPtr result);'
    $result = [UIntPtr]::Zero
    # HWND_BROADCAST, WM_SETTINGCHANGE, SMTO_ABORTIFHUNG, 5 s.
    [void][FlashTest.Broadcast]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, 'ImmersiveColorSet', 2, 5000, [ref]$result)
    EOF
    # The test package, written fresh each run: two applications, one of them hidden from the app list,
    # and no executable or logo files, which registration from a folder does not check.
    pkg="{{cargo_target}}/win-ui-system-pkg"
    pkg_name=FlashTest.PackageEvents
    rm -rf "$pkg"
    write_manifest() {
        mkdir -p "$pkg/$1"
        cat >"$pkg/$1/AppxManifest.xml" <<EOF
    <?xml version="1.0" encoding="utf-8"?>
    <Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
             xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
             xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
             xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
             IgnorableNamespaces="uap uap10 rescap">
      <Identity Name="$pkg_name" Publisher="CN=FlashTest" Version="$2" ProcessorArchitecture="neutral" />
      <Properties>
        <DisplayName>Flash Test</DisplayName>
        <PublisherDisplayName>Flash Test</PublisherDisplayName>
        <Logo>logo.png</Logo>
      </Properties>
      <Dependencies>
        <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.22000.0" MaxVersionTested="10.0.26100.0" />
      </Dependencies>
      <Resources>
        <Resource Language="en-us" />
      </Resources>
      <Applications>
        <Application Id="Main" Executable="test.exe" uap10:RuntimeBehavior="packagedClassicApp" uap10:TrustLevel="mediumIL">
          <uap:VisualElements DisplayName="$3" Description="test" BackgroundColor="transparent" Square150x150Logo="logo.png" Square44x44Logo="logo.png" />
        </Application>
        <Application Id="Hidden" Executable="test.exe" uap10:RuntimeBehavior="packagedClassicApp" uap10:TrustLevel="mediumIL">
          <uap:VisualElements DisplayName="Flash Test Hidden" Description="test" BackgroundColor="transparent" Square150x150Logo="logo.png" Square44x44Logo="logo.png" AppListEntry="none" />
        </Application>
      </Applications>
      <Capabilities>
        <rescap:Capability Name="runFullTrust" />
      </Capabilities>
    </Package>
    EOF
    }
    write_manifest v1 1.0.0.0 "Flash Test One"
    write_manifest v2 1.0.0.1 "Flash Test Two"
    package() { powershell.exe -NoProfile -Command "\$ErrorActionPreference = 'Stop'; $1" >/dev/null; }
    registered() { powershell.exe -NoProfile -Command "@(Get-AppxPackage -Name '$pkg_name').Count" | tr -d '\r'; }
    remove_package() { package "Get-AppxPackage -Name '$pkg_name' | ForEach-Object { Remove-AppxPackage -Package \$_.PackageFullName }"; }
    # A registration left by an earlier run would turn the first step's install into a downgrade.
    [ "$(registered)" = 0 ] || remove_package
    read_mode() { powershell.exe -NoProfile -Command "(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize').$1" | tr -d '\r'; }
    apps="$(read_mode AppsUseLightTheme)"
    system="$(read_mode SystemUsesLightTheme)"
    [ -n "$apps" ] && [ -n "$system" ] || { echo "win-ui-system: the light/dark mode could not be read" >&2; exit 1; }
    mode() { powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$switch")" -Apps "$1" -System "$2" >/dev/null; }
    restore() {
        mode "$apps" "$system" || true
        [ "$(read_mode AppsUseLightTheme)/$(read_mode SystemUsesLightTheme)" = "$apps/$system" ] \
            && echo "win-ui-system: light/dark mode set back ($apps/$system)" \
            || echo "win-ui-system: the light/dark mode was NOT set back to $apps/$system; set it in Settings" >&2
        if [ "$(registered)" != 0 ]; then
            remove_package || true
            [ "$(registered)" = 0 ] \
                && echo "win-ui-system: the test package was still registered and is removed" \
                || echo "win-ui-system: the test package $pkg_name is still registered; remove it with Remove-AppxPackage" >&2
        fi
        rm -rf "$pkg"
    }
    trap restore EXIT
    aumid="$("{{just_executable()}}" --justfile "{{justfile()}}" _win-aumid)"
    (cd apps/windows && "{{dotnet}}" build Flash.UiTests >/dev/null)
    echo "win-ui-system: do not type or click for about 1 minute; the light/dark mode switches and comes back, and a test package is registered and removed"
    (cd apps/windows && FLASH_UI_APP="$aumid" FLASH_UI_SCRATCH="$(cygpath -w "{{cargo_target}}/win-ui")" \
        FLASH_UI_SYSTEM="$(cygpath -w "$talk")" FLASH_UI_COUNT_FILE="$(cygpath -w "$count")" FLASH_UI_SHOTS="$(cygpath -w "$shots")" \
        "{{dotnet}}" test --project Flash.UiTests --no-build) &
    tests=$!
    while kill -0 "$tests" 2>/dev/null; do
        ask="$(cat "$talk/ask" 2>/dev/null || true)"
        if [ -n "$ask" ] && [ "$ask" != done ] && [ ! -e "$talk/go-$ask" ]; then
            case "$ask" in
                # A failed change is reported and still answered, so the loop keeps serving the test and
                # the step fails on its own assertion instead of the recipe exiting under it.
                theme-light) mode 1 1 || echo "win-ui-system: $ask failed" >&2 ;;
                theme-dark) mode 0 0 || echo "win-ui-system: $ask failed" >&2 ;;
                package-v1) package "Add-AppxPackage -Register '$(cygpath -w "$pkg/v1/AppxManifest.xml")'" || echo "win-ui-system: $ask failed" >&2 ;;
                package-v2) package "Add-AppxPackage -Register '$(cygpath -w "$pkg/v2/AppxManifest.xml")'" || echo "win-ui-system: $ask failed" >&2 ;;
                package-remove) remove_package || echo "win-ui-system: $ask failed" >&2 ;;
                *) echo "win-ui-system: unknown request $ask" >&2 ;;
            esac
            : >"$talk/go-$ask"
        fi
        sleep 0.2
    done
    rc=0
    wait "$tests" || rc=$?
    "{{dotnet}}" build-server shutdown >/dev/null
    rm -rf "$talk"
    expected="{{win_ui_system_steps}}"
    # Working-only, as in the other suites: some steps alone are never the merge proof.
    [ -z "${FLASH_UI_STEPS_ONLY:-}" ] || expected="$(tr ',' ' ' <<<"$FLASH_UI_STEPS_ONLY")"
    got="$({ cut -d' ' -f1 "$count" 2>/dev/null || true; } | tr '\n' ' ' | sed 's/ $//')"
    if [ "$got" != "$expected" ]; then
        echo "win-ui-system: the steps that passed were '$got'" >&2
        echo "win-ui-system: expected '$expected'" >&2
        exit 1
    fi
    cat "$count"
    [ "$rc" -eq 0 ] || { echo "win-ui-system: dotnet test failed with $rc" >&2; exit "$rc"; }
    [ -z "${FLASH_UI_STEPS_ONLY:-}" ] || { echo "win-ui-system: partial run: not a merge result" >&2; exit 1; }
    echo "win-ui-system: all $(wc -w <<<"$expected") steps passed; screenshots in $shots"

# Old estimates are cleared first, so a bench that stopped running fails instead of passing on
# stale numbers. Every bench is built before the first one runs, so no compile shares the CPU
# with a measurement.
# The budget gate: every bench built once, then run, then `cargo xtask budgets`.
[working-directory: 'core']
bench:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo xtask budgets --clear
    cargo bench --locked {{bench_targets}} --no-run
    # Benches measure alone: the earlier gates leave load behind (load 8.5 pushed index/build_1m
    # from 195 to 242 ms).
    just _wait-for-quiet bench
    cargo bench --locked {{bench_targets}} -- --quick --noplot
    # One laptop spike (calc/eval_mix 2.45 us against 1.93 us, then 1.93 again on a rerun) must not
    # fail a push; a real regression fails the second, fresh measurement too. Only the missed ids
    # are measured again (their estimates deleted, the rest kept), then every id is checked again,
    # so the retry costs seconds instead of the whole bench run.
    if ! cargo xtask budgets; then
        filter="$(cargo xtask budgets --retry)"
        echo "bench: over budget once; measuring $filter again before failing"
        cargo bench --locked {{bench_targets}} -- --quick --noplot "$filter"
        cargo xtask budgets
    fi

# Rewrites the local baseline on purpose (after a deliberate speed-up or a new machine).
[working-directory: 'core']
bench-rebaseline:
    cargo xtask budgets --clear
    cargo bench --locked {{bench_targets}} --no-run
    cargo bench --locked {{bench_targets}} -- --quick --noplot
    cargo xtask budgets --rebaseline

# frizbee against nucleo-matcher on the same work; not part of `check`, not budgeted.
[working-directory: 'core']
bench-compare:
    cargo bench --locked -p flash-search --features nucleo --bench compare -- --quick --noplot

hooks:
    git config core.hooksPath .githooks

# Builds CHANGELOG.md and prints the next version from conventional commits.
release:
    git cliff --bump -o CHANGELOG.md
    git cliff --bumped-version

# Manual live probe against the real network for first-party plugins (never runs in any gate).
# Prints outcome classes, statuses, shapes, counts, and durations only; never user text or keys.
plugins-live: node-check
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --manifest-path core/Cargo.toml --locked -p flash-cli
    cli="{{cargo_target}}/debug/flash"
    if [ ! -x "$cli" ] && [ -x "{{cargo_target}}/debug/flash.exe" ]; then
        cli="{{cargo_target}}/debug/flash.exe"
    fi
    FLASH_CLI="$cli" "$FLASH_NODE" --input-type=module -e '
      import { startPlugin } from "./sdk/types/testing.mts";
      const gt = await startPlugin("./plugins/google-translate");
      try {
        for (const [label, q] of [
          ["gt-get", "günaydın, nasılsın"],
          ["gt-pronun", "konnichiwa"],
          ["gt-corr", "helo wrld"],
          ["gt-post", "hello world ".repeat(220)],
        ]) {
          const r = await gt.query(q);
          console.log(`${label}: state=${r.state} rows=${r.rows.length} ms=${r.ms} id=${r.rows[0]?.id ?? "none"}`);
        }
        await gt.setSettings({ apiKey: "test-key-not-real" });
        const keyed = await gt.query("merhaba");
        console.log(`gt-fake-key: state=${keyed.state} rows=${keyed.rows.length} ms=${keyed.ms} id=${keyed.rows[0]?.id ?? "none"}`);
      } finally {
        await gt.close();
      }
      const sym = await startPlugin("./plugins/symbols");
      try {
        for (const [label, w] of [["sym-arrow", "->"], ["sym-check", "check"]]) {
          const r = await sym.query(w);
          console.log(`${label}: state=${r.state} rows=${r.rows.length} ms=${r.ms} id=${r.rows[0]?.id ?? "none"}`);
        }
      } finally {
        await sym.close();
      }
      const pal = await startPlugin("./plugins/color-palette");
      try {
        const r = await pal.query("#3B82F6");
        console.log(`palette-blue: state=${r.state} rows=${r.rows.length} ms=${r.ms}`);
      } finally {
        await pal.close();
      }
    '

# Formats and lints the Linux GTK4 shell workspace.
[working-directory: 'apps/linux']
linux-lint:
    cargo fmt --all -- --check
    cargo clippy --locked --all-targets -- -D warnings

# Runs the headless unit tests for the Linux GTK4 shell.
[working-directory: 'apps/linux']
linux-test:
    cargo test --locked

# Builds the Linux launcher binary and its core helper binaries (`flash-box`, `flash`) in release mode.
linux-app:
    #!/usr/bin/env bash
    set -euo pipefail
    (cd core && cargo build {{linux_helpers_args}})
    (cd apps/linux && cargo build --locked --release)

# Builds the Arch Linux package into the cargo target folder using packaging/arch/PKGBUILD.
linux-package:
    #!/usr/bin/env bash
    set -euo pipefail
    out="{{cargo_target}}/arch"
    mkdir -p "$out"
    cd packaging/arch
    FLASH_SRC_DIR="{{justfile_directory()}}" PKGDEST="$out" BUILDDIR="$out/build" makepkg -f
