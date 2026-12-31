#!/usr/bin/env bash
# Example-level tests: positive examples check clean, negative examples
# fail with the expected diagnostic codes, weather APK builds.
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release --quiet || exit 1
LAGHU=./target/release/laghu
fail=0
# FFI link set for host harnesses including generated Lab native.c
# (0.11.0): bundled C source + Rust staticlib via the C ABI.
ffi_tmp="$(mktemp -d)"
rustc --edition=2021 -O -C panic=abort --crate-type staticlib \
    examples/rust_ffi.rs -o "$ffi_tmp/librust_ffi.a" 2>/dev/null
FFI_LIBS="examples/lab_native.c $ffi_tmp/librust_ffi.a -ldl -pthread -lm"

expect_ok() {
    if "$LAGHU" check "$1" >/dev/null 2>&1; then echo "ok   $1 checks clean";
    else echo "FAIL $1 should check clean"; fail=1; fi
}
expect_code() {
    out="$("$LAGHU" check "$1" 2>&1)"; code=$?
    if [ $code -ne 0 ] && echo "$out" | grep -q "error\[$2\]"; then echo "ok   $1 fails with $2";
    else echo "FAIL $1 should fail with $2 (exit $code)"; echo "$out"; fail=1; fi
}

expect_ok examples/hello.laghu
expect_ok examples/weather.laghu
expect_ok examples/lab.laghu
expect_ok examples/library.laghu
expect_ok examples/matched.laghu
expect_ok examples/material.laghu
expect_ok examples/extframe/extframe.laghu
expect_code examples/bad-extframe.laghu E1304
expect_code examples/bad-theme.laghu E3903
expect_code examples/bad-draw-io.laghu E2001
expect_code examples/bad-canvas-io.laghu E2001
expect_code examples/bad-missing-label.laghu E1001
expect_code examples/bad-missing-label.laghu E1002
expect_code examples/bad-gps-no-cap.laghu E1101
expect_code examples/bad-nonserializable-state.laghu E3001
expect_code examples/bad-when.laghu E1201
expect_code examples/bad-background-interval.laghu E2101
expect_code examples/bad-navigate-unknown.laghu E1501
expect_code examples/bad-navigate-draw.laghu E1502
expect_code examples/bad-duplicate-screen.laghu E1503
expect_code examples/bad-collection-shape.laghu E3101
expect_code examples/bad-collection-misuse.laghu E3102
expect_code examples/bad-record-field.laghu E3103
expect_code examples/bad-collection-arg.laghu E3104
expect_code examples/bad-collection-filter.laghu E3105
expect_code examples/bad-collection-sort.laghu E3106
expect_code examples/bad-row-template.laghu E3107
expect_code examples/bad-budget-wakeups.laghu E2201
expect_code examples/bad-polling-no-optin.laghu E2202
expect_code examples/bad-wakelock-no-decl.laghu E2203
expect_code examples/bad-notify-no-decl.laghu E2204
expect_code examples/bad-share-target-no-field.laghu E1601
expect_code examples/bad-share-target-mime.laghu E1602
expect_code examples/bad-deeplink.laghu E1603
expect_code examples/bad-pickfile-draw.laghu E1604
expect_code examples/bad-spawn-draw.laghu E1701
expect_code examples/bad-blocking-handler.laghu E1702
expect_code examples/bad-task-state-capture.laghu E1703
expect_code examples/bad-spawn-loop.laghu E1704
expect_code examples/bad-channel-no-decl.laghu E1705
expect_code examples/bad-arena-escape.laghu E1801
expect_code examples/bad-arena-draw.laghu E1802
expect_code examples/bad-handle-state.laghu E1803
expect_code examples/bad-extern-draw.laghu E1901
expect_code examples/bad-extern-type.laghu E1902
expect_code examples/bad-extern-source.laghu E1903
expect_code examples/bad-migration-probes.laghu E1404
# Phase 1.3 expression typing: ill-typed programs get E3201-E3208
# with fixes instead of C compile failures (gallery 62 codes).
expect_code examples/bad-type-mismatch.laghu E3201
expect_code examples/bad-unknown-field.laghu E3202
expect_code examples/bad-arity.laghu E3203
expect_code examples/bad-condition.laghu E3204
expect_code examples/bad-return-type.laghu E3205
expect_code examples/bad-optional.laghu E3206
expect_code examples/bad-cap-misuse.laghu E3207
expect_code examples/bad-unknown-type.laghu E3208
# Phase 1.5 facade extension points: declaration/context/result-field
# diagnostics E2301-E2303.
expect_code examples/bad-facade-decl.laghu E2301
expect_code examples/bad-facade-permission.laghu E2301
expect_code examples/bad-facade-duplicate.laghu E2301
expect_code examples/bad-facade-draw.laghu E2302
expect_code examples/bad-facade-background.laghu E2302
expect_code examples/bad-facade-field.laghu E2303
expect_code examples/bad-facade-field-type.laghu E2303
# Phase 1.6/1.7 memory/startup/size budgets E2401-E2403.
expect_code examples/bad-memory-budget.laghu E2401
expect_code examples/bad-alloc-budget.laghu E2402
expect_code examples/bad-size-budget.laghu E2403
# Phase 4 consolidation (0.24.0): vendored cap E2404, map shape/arg,
# dictionary-passing List<T> ceiling E3402.
expect_code examples/bad-vendored-cap.laghu E2404
expect_code examples/bad-map-shape.laghu E3101
expect_code examples/bad-map-arg.laghu E3104
expect_code examples/bad-generic-list-dict.laghu E3402
# Depth/win slices: Set shape/arg/method, generic Set<T> ceiling.
expect_code examples/bad-set-shape.laghu E3101
expect_code examples/bad-set-arg.laghu E3104
expect_code examples/bad-set-method.laghu E3102
expect_code examples/bad-generic-set-dict.laghu E3402
# Phase 3 library surface E3301/E3302 (gallery 87 codes).
expect_code examples/bad-library-shape.laghu E3301
expect_code examples/bad-list-select.laghu E3302
expect_code examples/bad-cover.laghu E3302
expect_code examples/bad-segmented.laghu E4012
expect_code examples/bad-primitive-arg.laghu E4012

# Structured diagnostics for AI repair loops (spec §11.9)
json_out="$("$LAGHU" check --json examples/bad-missing-label.laghu || true)"
if echo "$json_out" | grep -q '"code":"E1001"'; then
    echo "ok   --json diagnostics"
else
    echo "FAIL --json diagnostics"; fail=1
fi

# Effect table CLI (0.8.0): text + JSON inferred sets per declaration.
effects_out="$("$LAGHU" check --effects examples/lab.laghu)"
effects_json="$("$LAGHU" check --json --effects examples/weather.laghu)"
if echo "$effects_out" | grep -q "screen.draw EffectsSection \[\]" \
   && echo "$effects_out" | grep -q "screen.handler EffectsSection \[io, notifies, wakesRadio\]" \
   && echo "$effects_out" | grep -q "fun labNotifyDemo \[notifies\]" \
   && echo "$effects_json" | grep -q '"kind":"background"' \
   && echo "$effects_json" | grep -q '"wakesRadio"'; then
    echo "ok   check --effects table (text + json)"
else
    echo "FAIL check --effects table"; fail=1
fi

# Layout report CLI (0.11.0): text + JSON compiler-chosen storage.
layout_out="$("$LAGHU" check --layout examples/lab.laghu)"
layout_json="$("$LAGHU" check --json --layout examples/lab.laghu)"
if echo "$layout_out" | grep -q "record LabItem size=32 layout=soa pinned=no" \
   && echo "$layout_out" | grep -q "pvNode size=272" \
   && echo "$layout_out" | grep -q "pool scratch capacity=64" \
   && echo "$layout_json" | grep -q '"layout"'; then
    echo "ok   check --layout report (text + json)"
else
    echo "FAIL check --layout report"; fail=1
fi

# State-schema regression + Phase 1.1 migration (device-found
# 2026-12-17 "Hello, 72"): weather persisted bytes (legacy and
# descriptor forms) into hello restore must yield defaults — weather
# has no count:Int/name:String to migrate; matching schema round-trips;
# legacy exact-fingerprint saves restore positionally (weather carry);
# descriptor saves migrate by exact name+type (added default, removed
# dropped, type-changed reset alone, reordered by name). Host-compiles
# generated C against a JNI stub, normal + ASan/UBSan.
schema_tmp="$(mktemp -d)"
"$LAGHU" build examples/hello.laghu -o "$schema_tmp/hello-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$schema_tmp/weather-gen" >/dev/null
weather_schema="$(grep -o 'laghustate1:[0-9a-f]*' "$schema_tmp/weather-gen/native.c" | head -1)"
hello_schema="$(grep -o 'laghustate1:[0-9a-f]*' "$schema_tmp/hello-gen/native.c" | head -1)"
if [ -n "$weather_schema" ] && [ -n "$hello_schema" ] && [ "$weather_schema" != "$hello_schema" ] \
   && [ "$weather_schema" = "laghustate1:9aaeda4f4e286ca0" ] \
   && grep -q 'LAGHU_SCHEMA_DESCRIPTOR "schema2\\tf:count:Int\\tf:name:String\\ts:Hello"' "$schema_tmp/hello-gen/native.c" \
   && grep -q 'f:tempF:Int' "$schema_tmp/weather-gen/native.c" \
   && grep -q 'descriptor-migration' "$schema_tmp/hello-gen/native.c" \
   && grep -q 'legacy-exact-positional' "$schema_tmp/hello-gen/native.c" \
   && cc -std=c11 -Wall -Wextra -Wno-unused-function -I tests/jni_stub -o "$schema_tmp/state_harness" \
        tests/state_harness.c "$schema_tmp/hello-gen/native.c" \
   && "$schema_tmp/state_harness" "$weather_schema" \
   && cc -std=c11 -Wall -Wextra -Wno-unused-function -fsanitize=address,undefined \
        -I tests/jni_stub -o "$schema_tmp/state_harness_asan" \
        tests/state_harness.c "$schema_tmp/hello-gen/native.c" \
   && "$schema_tmp/state_harness_asan" "$weather_schema"; then
    echo "ok   state schema migration harness (O2 + ASan; weather fingerprint held)"
else
    echo "FAIL state schema migration harness"; fail=1
fi
rm -rf "$schema_tmp"

# Wall-clock intrinsics DST vectors (0.29.0, Clock Phase 0): C
# fallback path in two zones — America/New_York spring 2026-03-08
# 2:30 gap -> 3:00, fall 2026-11-01 1:30 first occurrence;
# Pacific/Auckland spring 2026-09-27 2:30 -> 3:00, fall
# 2026-04-05 2:30 first occurrence. Days are local epoch days.
time_tmp="$(mktemp -d)"
"$LAGHU" build examples/hello.laghu -o "$time_tmp/hello-gen" >/dev/null
if cc -std=c11 -Wall -Wextra -Wno-unused-function -I tests/jni_stub -DLAGHU_NATIVE_C="\"$time_tmp/hello-gen/native.c\"" -o "$time_tmp/time_harness" \
        tests/time_harness.c \
   && TZ=America/New_York "$time_tmp/time_harness" America/New_York 20520 2 30 180 20758 1 30 \
   && TZ=Pacific/Auckland "$time_tmp/time_harness" Pacific/Auckland 20723 2 30 180 20548 2 30; then
    echo "ok   wall-clock DST vectors (New_York + Auckland, gap/overlap/round-trip)"
else
    echo "FAIL wall-clock DST vectors"; fail=1
fi
rm -rf "$time_tmp"

# Live weather + diagnostics generation (0.3.0): weather host carries the
# Open-Meteo facade + runtime permission; hello carries diagnostics only.
gen_tmp="$(mktemp -d)"
"$LAGHU" build examples/weather.laghu -o "$gen_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$gen_tmp/hello-gen" >/dev/null
if grep -q "api.open-meteo.com" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "requestPermissions" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "Run scenario" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "Run scenario" "$gen_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "open-meteo" "$gen_tmp/hello-gen/MainActivity.kt" \
   && grep -q "nativeWeatherResult" "$gen_tmp/weather-gen/native.c" \
   && grep -q "diagFetchCount" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "loadDiagCounters" "$gen_tmp/hello-gen/MainActivity.kt" \
   && grep -q "timedCrossing" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "scenarioExecutor.execute" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "cachedKept=" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "framesWithNoUiRefresh" "$gen_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q "lastCrossingMs=-1" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "LaghuWidgetProvider" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "LaghuRefreshJob" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "setPeriodic" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "RECEIVE_BOOT_COMPLETED" "$gen_tmp/weather-gen/AndroidManifest.xml" \
   && grep -q "ACCESS_NETWORK_STATE" "$gen_tmp/weather-gen/AndroidManifest.xml" \
   && grep -q "BIND_JOB_SERVICE" "$gen_tmp/weather-gen/AndroidManifest.xml" \
   && grep -q "catch (e: SecurityException)" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "diagScheduleError" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "widget_line_0" "$gen_tmp/weather-gen/res/layout/laghu_widget.xml" \
   && grep -q "laghu_widget_bg" "$gen_tmp/weather-gen/res/layout/laghu_widget.xml" \
   && grep -q "corners" "$gen_tmp/weather-gen/res/drawable/laghu_widget_bg.xml" \
   && grep -q "onEnabled" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "widgetLinesFromPersistedState" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "WIDGET_LINE_COUNT = 3" "$gen_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q "nativeGetStatus().toString()" "$gen_tmp/weather-gen/MainActivity.kt" \
   && grep -q "laghu_widget_info" "$gen_tmp/weather-gen/AndroidManifest.xml" \
   && ! grep -q "AppWidgetProvider" "$gen_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "JobScheduler" "$gen_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "RECEIVE_BOOT_COMPLETED" "$gen_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q "ACCESS_NETWORK_STATE" "$gen_tmp/hello-gen/AndroidManifest.xml" \
   && [ ! -d "$gen_tmp/hello-gen/res" ]; then
    echo "ok   live weather facade + diagnostics + widget/background generation"
else
    echo "FAIL live weather facade + diagnostics + widget/background generation"; fail=1
fi
rm -rf "$gen_tmp"

# Laghu Lab + multi-screen generation (0.5.0)
lab_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$lab_tmp/lab-gen" >/dev/null
if grep -q "Laghu Lab" "$lab_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "POST_NOTIFICATIONS" "$lab_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "android.permission.INTERNET" "$lab_tmp/lab-gen/AndroidManifest.xml" \
   && ! grep -q "ACCESS_FINE_LOCATION" "$lab_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "LAGHU_SCREEN_COUNT 10" "$lab_tmp/lab-gen/native.c" \
   && grep -q "when (nativeCurrentScreen())" "$lab_tmp/lab-gen/MainActivity.kt" \
   && grep -q "runLabTest" "$lab_tmp/lab-gen/MainActivity.kt" \
   && grep -q "not built yet" examples/lab.laghu; then
    echo "ok   laghu lab multi-screen generation"
else
    echo "FAIL laghu lab multi-screen generation"; fail=1
fi
rm -rf "$lab_tmp"

# Collections + Lab State section (0.6.0): persistent-vector gate,
# sharing counts, round-trips, replay, schema reset, leak accounting.
# Host harness includes generated Lab native.c; run O2 (timing verdict)
# and ASan/UBSan (memory correctness; gate timing exempt there).
coll_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$coll_tmp/lab-gen" >/dev/null
if grep -q "SoA stored layout: LaghuPVLabItem" "$coll_tmp/lab-gen/native.c" \
   && grep -q "labStateGate" "$coll_tmp/lab-gen/native.c" \
   && ! grep -q "rendering capped at 50" "$coll_tmp/lab-gen/MainActivity.kt" \
   && grep -q "LaghuListAdapter" "$coll_tmp/lab-gen/MainActivity.kt" \
   && grep -q "nativeGetItemsRow" "$coll_tmp/lab-gen/MainActivity.kt" \
   && grep -q "laghu_builtin_labCollections" "$coll_tmp/lab-gen/native.c" \
   && grep -q "laghu_builtin_labCollectionsSharing" "$coll_tmp/lab-gen/native.c" \
   && grep -q "ops=remove/insert/sortBy(value)" "$coll_tmp/lab-gen/native.c" \
   && grep -q "sharedTrieNodes=" "$coll_tmp/lab-gen/native.c" \
   && grep -q "oobNoops=" "$coll_tmp/lab-gen/native.c" \
   && grep -q "\[image: Item image\]" "$coll_tmp/lab-gen/native.c" \
   && grep -q "rCollections: String" examples/lab.laghu \
   && grep -q "collections: \${state.rCollections}" examples/lab.laghu \
   && grep -q "collectionsSharing: \${state.rCollectionsSharing}" examples/lab.laghu \
   && grep -q "fun labCollectionsDemo" examples/lab.laghu \
   && grep -q "state.items.sortBy(value)" examples/lab.laghu \
   && grep -q "imagePlaceholder(label" examples/lab.laghu \
   && cc -O2 -std=c11 -Wno-unused-function -Wno-unused-parameter -Wno-misleading-indentation -Wno-discarded-qualifiers \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$coll_tmp/lab-gen/native.c\"" \
        -o "$coll_tmp/collections_harness" tests/collections_harness.c $FFI_LIBS \
   && "$coll_tmp/collections_harness" \
   && cc -std=c11 -Wno-unused-function -Wno-unused-parameter -Wno-misleading-indentation -Wno-discarded-qualifiers \
        -fsanitize=address,undefined -DLAGHU_HARNESS_ASAN \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$coll_tmp/lab-gen/native.c\"" \
        -o "$coll_tmp/collections_harness_asan" tests/collections_harness.c $FFI_LIBS \
   && "$coll_tmp/collections_harness_asan"; then
    echo "ok   collections persistent-vector harness (O2 + ASan)"
else
    echo "FAIL collections persistent-vector harness"; fail=1
fi
rm -rf "$coll_tmp"

# Retained rendering + damage + virtualized list (0.7.0; idle-window
# and list self-populate fixes 0.7.1): Lab/weather carry canvas display
# list + adapter; hello carries neither.
render_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$render_tmp/lab-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$render_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$render_tmp/hello-gen" >/dev/null
if grep -q "laghu_canvas_commands" "$render_tmp/lab-gen/native.c" \
   && grep -q "class LaghuCanvasView" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "invalidate(dirty)" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "updaters.add" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "runFrameTest" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "runDamageTest" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "runIdle5Test" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "bookkeepingRefreshes=" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "bookkeepingDraws=" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "verdictWriteExcluded=true" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "anchor.postDelayed" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "laghu_builtin_labEnsureItems" "$render_tmp/lab-gen/native.c" \
   && grep -q "external fun nativeLabEnsureItems" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "selfPopulated=" "$render_tmp/lab-gen/MainActivity.kt" \
   && ! grep -q "populate 10000 first" "$render_tmp/lab-gen/MainActivity.kt" \
   && ! grep -q "PARTIAL list" "$render_tmp/lab-gen/MainActivity.kt" \
   && grep -q "AccessibilityNodeInfo?" "$render_tmp/lab-gen/MainActivity.kt" \
   && ! grep -q "external fun nativeLabEnsureItems" "$render_tmp/hello-gen/MainActivity.kt" \
   && grep -q "laghu_canvas_commands" "$render_tmp/weather-gen/native.c" \
   && grep -q "laghustate1:9aaeda4f4e286ca0" "$render_tmp/weather-gen/native.c" \
   && grep -q "nativeGetHourlyRow" "$render_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q "LaghuCanvasView" "$render_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "LaghuListAdapter" "$render_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "laghu_canvas_commands" "$render_tmp/hello-gen/native.c"; then
    echo "ok   retained rendering/damage/virtualized generation (hello excluded)"
else
    echo "FAIL retained rendering generation"; fail=1
fi
rm -rf "$render_tmp"

# Effects & energy (0.8.0): effect table constant, notification channel
# + permission at use + tap intent, radio coalescing counters, wakeup/
# battery verdicts in Lab; weather keeps fingerprint/no notification;
# hello carries none of the slice.
fx_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$fx_tmp/lab-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$fx_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$fx_tmp/hello-gen" >/dev/null
if grep -q "laghu_builtin_labEffectTable" "$fx_tmp/lab-gen/native.c" \
   && grep -q "screen.draw EffectsSection" "$fx_tmp/lab-gen/native.c" \
   && grep -q "laghu_queue_request" "$fx_tmp/lab-gen/native.c" \
   && grep -q "NotificationChannel" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "POST_NOTIFICATIONS), 42" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "setContentIntent(tap)" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "fetchesCoalesced" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "coalesceWindowMs=250" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "effectsVerdict" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "wakeupsVerdict" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "point-in-time read, not a drain claim" "$fx_tmp/lab-gen/MainActivity.kt" \
   && grep -q "POST_NOTIFICATIONS" "$fx_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "laghustate1:9aaeda4f4e286ca0" "$fx_tmp/weather-gen/native.c" \
   && ! grep -q "POST_NOTIFICATIONS" "$fx_tmp/weather-gen/AndroidManifest.xml" \
   && ! grep -q "NotificationChannel" "$fx_tmp/weather-gen/MainActivity.kt" \
   && grep -q "fetchInFlight" "$fx_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q "uses-permission" "$fx_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q "NotificationManager" "$fx_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "open-meteo" "$fx_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "PARTIAL_WAKE_LOCK" "$fx_tmp/hello-gen/MainActivity.kt"; then
    echo "ok   effects/energy generation (hello excluded, weather fingerprint held)"
else
    echo "FAIL effects/energy generation"; fail=1
fi
rm -rf "$fx_tmp"

# Verdict-field distinctness (0.8.1): no Lab verdict line binds the
# generic labResult; background/bridge/host have dedicated fields and
# delivery writes only the dedicated setter (labResult fallback once).
verdict_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$verdict_tmp/lab-gen" >/dev/null
if ! grep -q 'state\.labResult' examples/lab.laghu \
   && grep -q 'rBackground: String = "not run yet"' examples/lab.laghu \
   && grep -q 'rBridge: String = "not run yet"' examples/lab.laghu \
   && grep -q 'rHost: String = "not run yet"' examples/lab.laghu \
   && grep -q '"background" -> "nativeSetRBackground"' "$verdict_tmp/lab-gen/MainActivity.kt" \
   && grep -q '"bridge" -> "nativeSetRBridge"' "$verdict_tmp/lab-gen/MainActivity.kt" \
   && grep -q '"all" -> "nativeSetRHost"' "$verdict_tmp/lab-gen/MainActivity.kt" \
   && [ "$(grep -c 'getMethod("nativeSetLabResult"' "$verdict_tmp/lab-gen/MainActivity.kt")" = "1" ]; then
    echo "ok   verdict fields distinct per test (0.8.1)"
else
    echo "FAIL verdict field distinctness"; fail=1
fi
rm -rf "$verdict_tmp"

# Energy drain scenarios (0.13.0 Phase 0.3): 600s idle/animation/fetch
# in Lab Effects only, dedicated verdict fields + delivery, plugged
# PARTIAL logic, run-all exclusion label; weather/hello carry no
# drain code, weather fingerprint held, hello permission-free.
drain_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$drain_tmp/lab-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$drain_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$drain_tmp/hello-gen" >/dev/null
if grep -q 'rDrainIdle: String = "not run yet"' examples/lab.laghu \
   && grep -q 'rDrainAnim: String = "not run yet"' examples/lab.laghu \
   && grep -q 'rDrainFetch: String = "not run yet"' examples/lab.laghu \
   && grep -q 'hostTest("drainIdle")' examples/lab.laghu \
   && grep -q 'hostTest("drainCancel")' examples/lab.laghu \
   && grep -q 'Run-all EXCLUDES the three 10min drain scenarios' examples/lab.laghu \
   && grep -q '"drainIdle" -> "nativeSetRDrainIdle"' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q '"drainAnim" -> "nativeSetRDrainAnim"' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q '"drainFetch" -> "nativeSetRDrainFetch"' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'runDrainTest("drainFetch")' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'cancelDrainScenario()' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'BATTERY_PROPERTY_CHARGE_COUNTER' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'BATTERY_PROPERTY_CURRENT_NOW' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'chargeCounterDeltaUah=' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'pluggedAny -> "PARTIAL"' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'WARNING pluggedIn drainMeaningless verdictWillBePARTIAL' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'deliberatePeriodicFetchEvery5s notCoalesced=true pingNetworkNotUsed=true' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'workload=animTickCanvasEveryVsync' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'drain600s excluded from run-all' "$drain_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'nativeSetRDrainIdle' "$drain_tmp/lab-gen/native.c" \
   && grep -q 'versionCode="58"' "$drain_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'versionName="0.31.0"' "$drain_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'laghustate1:9aaeda4f4e286ca0' "$drain_tmp/weather-gen/native.c" \
   && ! grep -q 'runDrainTest' "$drain_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q 'RDrainIdle' "$drain_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q 'chargeCounterDeltaUah' "$drain_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q 'runDrainTest' "$drain_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q 'RDrainIdle' "$drain_tmp/hello-gen/native.c" \
   && ! grep -q 'uses-permission' "$drain_tmp/hello-gen/AndroidManifest.xml"; then
    echo "ok   energy drain scenarios generation (Lab only, run-all excluded)"
else
    echo "FAIL energy drain scenarios generation"; fail=1
fi
rm -rf "$drain_tmp"

# Android correctness (0.9.0): share target + deep link filters in Lab
# manifest only, SAF/share host surface, config/permission/lifecycle
# verdicts; hello/weather carry no filters or SAF code, weather
# fingerprint held.
android_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$android_tmp/lab-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$android_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$android_tmp/hello-gen" >/dev/null
if grep -q "android.intent.action.SEND" "$android_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "android.intent.action.VIEW" "$android_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "android.intent.category.BROWSABLE" "$android_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'android:scheme="laghu"' "$android_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'android:host="lab"' "$android_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'android:pathPrefix="/android"' "$android_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "singleTop" "$android_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q "ACTION_OPEN_DOCUMENT" "$android_tmp/lab-gen/MainActivity.kt" \
   && grep -q "ACTION_CREATE_DOCUMENT" "$android_tmp/lab-gen/MainActivity.kt" \
   && grep -q "takePersistableUriPermission" "$android_tmp/lab-gen/MainActivity.kt" \
   && grep -q "persistedBeforeProcessing=true" "$android_tmp/lab-gen/MainActivity.kt" \
   && grep -q "configVerdict" "$android_tmp/lab-gen/MainActivity.kt" \
   && grep -q "permissionsVerdict" "$android_tmp/lab-gen/MainActivity.kt" \
   && grep -q "lifecycleVerdict" "$android_tmp/lab-gen/MainActivity.kt" \
   && grep -q "laghu_builtin_shareText" "$android_tmp/lab-gen/native.c" \
   && grep -q "shareTarget=declared" "$android_tmp/lab-gen/native.c" \
   && ! grep -q "android.intent.action.SEND" "$android_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q "BROWSABLE" "$android_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q "ACTION_OPEN_DOCUMENT" "$android_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "uses-permission" "$android_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q "android.intent.action.SEND" "$android_tmp/weather-gen/AndroidManifest.xml" \
   && ! grep -q "BROWSABLE" "$android_tmp/weather-gen/AndroidManifest.xml" \
   && ! grep -q "ACTION_OPEN_DOCUMENT" "$android_tmp/weather-gen/MainActivity.kt" \
   && grep -q "laghustate1:9aaeda4f4e286ca0" "$android_tmp/weather-gen/native.c"; then
    echo "ok   android correctness generation (hello/weather excluded)"
else
    echo "FAIL android correctness generation"; fail=1
fi
rm -rf "$android_tmp"

# Structured concurrency (0.10.0): native pool + channel in Lab only,
# poller/UI/lifecycle host surface, host harness O2 + ASan/UBSan
# (TSan runtime cannot start in this sandbox — labelled, not claimed).
conc_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$conc_tmp/lab-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$conc_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$conc_tmp/hello-gen" >/dev/null
if grep -q "laghu_task_spawn" "$conc_tmp/lab-gen/native.c" \
   && grep -q "LAGHU_CHANNEL_CAPACITY 16" "$conc_tmp/lab-gen/native.c" \
   && grep -q "nativeTaskPoll" "$conc_tmp/lab-gen/MainActivity.kt" \
   && grep -q "startTaskPoller" "$conc_tmp/lab-gen/MainActivity.kt" \
   && grep -q "runTaskUiTest" "$conc_tmp/lab-gen/MainActivity.kt" \
   && grep -q "taskLifecycleVerdict" "$conc_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'versionCode="58"' "$conc_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'versionName="0.31.0"' "$conc_tmp/lab-gen/AndroidManifest.xml" \
   && ! grep -q "laghu_task_spawn" "$conc_tmp/hello-gen/native.c" \
   && ! grep -q "nativeTaskPoll" "$conc_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "uses-permission" "$conc_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q "laghu_task_spawn" "$conc_tmp/weather-gen/native.c" \
   && ! grep -q "nativeTaskPoll" "$conc_tmp/weather-gen/MainActivity.kt" \
   && grep -q "laghustate1:9aaeda4f4e286ca0" "$conc_tmp/weather-gen/native.c" \
   && cc -O2 -std=c11 -Wno-unused-function -Wno-unused-parameter -Wno-misleading-indentation -Wno-discarded-qualifiers \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$conc_tmp/lab-gen/native.c\"" \
        -o "$conc_tmp/concurrency_harness" tests/concurrency_harness.c $FFI_LIBS \
   && timeout 60 "$conc_tmp/concurrency_harness" \
   && cc -std=c11 -Wno-unused-function -Wno-unused-parameter -Wno-misleading-indentation -Wno-discarded-qualifiers \
        -fsanitize=address,undefined \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$conc_tmp/lab-gen/native.c\"" \
        -o "$conc_tmp/concurrency_harness_asan" tests/concurrency_harness.c $FFI_LIBS \
   && timeout 120 "$conc_tmp/concurrency_harness_asan"; then
    echo "ok   structured concurrency harness (O2 + ASan; hello/weather excluded)"
else
    echo "FAIL structured concurrency harness/generation"; fail=1
fi
rm -rf "$conc_tmp"

# Memory/layout + interop (0.11.0): arena/handles/layout/alloc/FFI in
# Lab only, bundled sources copied by laghu build, JNI batching host
# surface; hello/weather carry no arena/handle/extern code, weather
# fingerprint held. Host harness O2 + ASan/UBSan.
mem_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$mem_tmp/lab-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$mem_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$mem_tmp/hello-gen" >/dev/null
if grep -q "laghu_arena_begin" "$mem_tmp/lab-gen/native.c" \
   && grep -q "LAGHU_POOL_CAPACITY 64" "$mem_tmp/lab-gen/native.c" \
   && grep -q "extern long long labCrc32" "$mem_tmp/lab-gen/native.c" \
   && grep -q "extern long long laghuRustAdler" "$mem_tmp/lab-gen/native.c" \
   && [ -f "$mem_tmp/lab-gen/lab_native.c" ] \
   && [ -f "$mem_tmp/lab-gen/rust_ffi.rs" ] \
   && grep -q "jniBatchVerdict" "$mem_tmp/lab-gen/MainActivity.kt" \
   && grep -q "val sumsMatch = perCallSum == batchedSum" "$mem_tmp/lab-gen/MainActivity.kt" \
   && grep -q "val pass = sumsMatch && batchedMs <= perCallMs" "$mem_tmp/lab-gen/MainActivity.kt" \
   && grep -q "laghu_builtin_labJniWork(long long start, long long count)" "$mem_tmp/lab-gen/native.c" \
   && grep -q "nativeLabJniWork" "$mem_tmp/lab-gen/MainActivity.kt" \
   && grep -q "nativeLabAllocStats" "$mem_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'versionCode="58"' "$mem_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'versionName="0.31.0"' "$mem_tmp/lab-gen/AndroidManifest.xml" \
   && ! grep -q "laghu_arena_begin" "$mem_tmp/hello-gen/native.c" \
   && ! grep -q "LAGHU_POOL_CAPACITY" "$mem_tmp/hello-gen/native.c" \
   && ! grep -q "labCrc32" "$mem_tmp/hello-gen/native.c" \
   && ! grep -q "external fun nativeLabJniWork" "$mem_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q "uses-permission" "$mem_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q "laghu_arena_begin" "$mem_tmp/weather-gen/native.c" \
   && ! grep -q "labCrc32" "$mem_tmp/weather-gen/native.c" \
   && grep -q "laghustate1:9aaeda4f4e286ca0" "$mem_tmp/weather-gen/native.c" \
   && cc -O2 -std=c11 -Wno-unused-function -Wno-unused-parameter -Wno-misleading-indentation -Wno-discarded-qualifiers \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$mem_tmp/lab-gen/native.c\"" \
        -o "$mem_tmp/memory_harness" tests/memory_harness.c $FFI_LIBS \
   && timeout 60 "$mem_tmp/memory_harness" \
   && cc -std=c11 -Wno-unused-function -Wno-unused-parameter -Wno-misleading-indentation -Wno-discarded-qualifiers \
        -fsanitize=address,undefined \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$mem_tmp/lab-gen/native.c\"" \
        -o "$mem_tmp/memory_harness_asan" tests/memory_harness.c $FFI_LIBS \
   && timeout 120 "$mem_tmp/memory_harness_asan"; then
    echo "ok   memory/interop harness (O2 + ASan; hello/weather excluded)"
else
    echo "FAIL memory/interop harness/generation"; fail=1
fi
rm -rf "$mem_tmp" "$ffi_tmp"


# Schema migration Lab verdicts (Phase 1.1): dedicated fields, State
# buttons, run-all (runNativeTests) + Report inclusion, descriptor with
# record shape; weather fingerprint held, hello carries no verdict
# fields, version unchanged (coordinator bumps).
mig_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$mig_tmp/lab-gen" >/dev/null
"$LAGHU" build examples/weather.laghu -o "$mig_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$mig_tmp/hello-gen" >/dev/null
if grep -q 'rMigration: String = "not run yet"' examples/lab.laghu \
   && grep -q 'rMigrationType: String = "not run yet"' examples/lab.laghu \
   && grep -q 'rMigrationNav: String = "not run yet"' examples/lab.laghu \
   && grep -q 'state.rMigration = labMigration()' examples/lab.laghu \
   && grep -q 'state.rMigrationType = labMigrationType()' examples/lab.laghu \
   && grep -q 'state.rMigrationNav = labMigrationNav()' examples/lab.laghu \
   && grep -q 'Run schema migration test' examples/lab.laghu \
   && grep -q 'migration: ${state.rMigration}' examples/lab.laghu \
   && grep -q 'migrationType: ${state.rMigrationType}' examples/lab.laghu \
   && grep -q 'migrationNav: ${state.rMigrationNav}' examples/lab.laghu \
   && grep -q '97 codes total' examples/lab.laghu \
   && grep -q 'laghu_builtin_labMigration(void)' "$mig_tmp/lab-gen/native.c" \
   && grep -q 'migration(simulated old->new)' "$mig_tmp/lab-gen/native.c" \
   && grep -q 'foreignHeaderWithDescriptor->preservedByNameType=' "$mig_tmp/lab-gen/native.c" \
   && grep -q 'f:items:List<LabItem(id:Int;title:String;value:Int)>' "$mig_tmp/lab-gen/native.c" \
   && grep -q 'nativeSetRMigration' "$mig_tmp/lab-gen/native.c" \
   && grep -q 'versionCode="58"' "$mig_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'versionName="0.31.0"' "$mig_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'laghustate1:9aaeda4f4e286ca0' "$mig_tmp/weather-gen/native.c" \
   && ! grep -q 'rMigration' "$mig_tmp/weather-gen/native.c" \
   && ! grep -q 'rMigration' "$mig_tmp/hello-gen/native.c" \
   && ! grep -q 'uses-permission' "$mig_tmp/hello-gen/AndroidManifest.xml"; then
    echo "ok   schema migration Lab generation (weather fingerprint held, version unbumped)"
else
    echo "FAIL schema migration Lab generation"; fail=1
fi
rm -rf "$mig_tmp"

# Toolchain (0.12.0, spec §11.9/§12.2): fix/context/preview/fmt,
# content-hash check cache, hot-reload simulation, gallery count,
# vibe benchmark files. Host evidence, labelled.
tool_tmp="$(mktemp -d)"
cp examples/bad-missing-label.laghu "$tool_tmp/bad.laghu"
fix_out="$("$LAGHU" fix "$tool_tmp/bad.laghu")"
context_out="$("$LAGHU" context examples/weather.laghu)"
preview_out="$("$LAGHU" preview examples/hello.laghu)"
fmt_ok=1
for f in examples/hello.laghu examples/weather.laghu examples/lab.laghu; do
    "$LAGHU" fmt --stdout "$f" > "$tool_tmp/once.laghu"
    "$LAGHU" fmt --stdout "$tool_tmp/once.laghu" > "$tool_tmp/twice.laghu"
    cmp -s "$tool_tmp/once.laghu" "$tool_tmp/twice.laghu" || fmt_ok=0
done
export LAGHU_CACHE_DIR="$tool_tmp/cache"
cache_first="$("$LAGHU" check examples/hello.laghu)"
cache_second="$("$LAGHU" check examples/hello.laghu)"
unset LAGHU_CACHE_DIR
printf 'state S { count: Int = 0, old: Int = 1 }\nscreen H(state: S) { column { text("x") } }\n' > "$tool_tmp/v1.laghu"
printf 'state S { count: Int = 0, extra: Bool = false }\nscreen H(state: S) { column { text("x") } }\n' > "$tool_tmp/v2.laghu"
reload_out="$("$LAGHU" reload-sim "$tool_tmp/v1.laghu" "$tool_tmp/v2.laghu")"
"$LAGHU" build examples/lab.laghu -o "$tool_tmp/lab-gen" > "$tool_tmp/build-report.txt"
if echo "$fix_out" | grep -q "now checks clean" \
   && "$LAGHU" check "$tool_tmp/bad.laghu" >/dev/null \
   && echo "$context_out" | grep -q "contextRatioPct=" \
   && echo "$preview_out" | grep -q "accessibility tree:" \
   && echo "$preview_out" | grep -q 'button "Increment"' \
   && [ $fmt_ok -eq 1 ] \
   && echo "$cache_first" | grep -q "cache=miss" \
   && echo "$cache_second" | grep -q "cache=hit" \
   && echo "$reload_out" | grep -q "preserved=\[count\]" \
   && echo "$reload_out" | grep -q "deviceHotReload=not-built" \
   && echo "$reload_out" | grep -q "currentDeviceRule=descriptor-migration-by-name+type" \
   && grep -q "toolchain: checkColdMs=" "$tool_tmp/build-report.txt" \
   && grep -q "galleryCodes=101" "$tool_tmp/build-report.txt" \
   && grep -q "toolchainVerdict" "$tool_tmp/lab-gen/MainActivity.kt" \
   && grep -q "galleryVerdict" "$tool_tmp/lab-gen/MainActivity.kt" \
   && grep -q "PARTIAL hotReload" "$tool_tmp/lab-gen/MainActivity.kt" \
   && grep -q "nativeSetRToolchain" "$tool_tmp/lab-gen/native.c" \
   && grep -q 'versionCode="58"' "$tool_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'versionName="0.31.0"' "$tool_tmp/lab-gen/AndroidManifest.xml"; then
    echo "ok   toolchain fix/context/preview/fmt/cache/reload-sim/gallery"
else
    echo "FAIL toolchain commands"; fail=1
fi
rm -rf "$tool_tmp"

# Phase 1.5 facade extension points: declared host intrinsics in
# .laghu generate the pending-queue bridge (facade:<name>), host
# dispatch table, LaghuFacade stub slot (real labDeviceInfo/
# labVibrate demos), manifest permission only when declared, effect
# table facade rows, declarations count. Hello/weather declare no
# facade and must carry no facade code or permission. Version
# unbumped (coordinator finalizes).
facade_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$facade_tmp/lab-gen" > "$facade_tmp/build-report.txt"
"$LAGHU" build examples/weather.laghu -o "$facade_tmp/weather-gen" >/dev/null
"$LAGHU" build examples/hello.laghu -o "$facade_tmp/hello-gen" >/dev/null
facade_effects="$("$LAGHU" check --effects examples/lab.laghu)"
if grep -q 'facade fun labDeviceInfo() -> String into rFacade effects \[\]' examples/lab.laghu \
   && grep -q 'facade fun labVibrate(ms: Int) -> String into rFacadeVibrate effects \[io\] permission "android.permission.VIBRATE"' examples/lab.laghu \
   && grep -q 'rFacade: String = "not run yet"' examples/lab.laghu \
   && grep -q 'rFacadeVibrate: String = "not run yet"' examples/lab.laghu \
   && grep -q 'Run facade labDeviceInfo test' examples/lab.laghu \
   && grep -q 'Run facade labVibrate 120ms test' examples/lab.laghu \
   && grep -q 'facade: ${state.rFacade}' examples/lab.laghu \
   && grep -q 'facadeVibrate: ${state.rFacadeVibrate}' examples/lab.laghu \
   && grep -q 'laghu_facade_labDeviceInfo(void)' "$facade_tmp/lab-gen/native.c" \
   && grep -q 'laghu_facade_labVibrate(long long ms)' "$facade_tmp/lab-gen/native.c" \
   && grep -q 'facade:labDeviceInfo' "$facade_tmp/lab-gen/native.c" \
   && grep -q 'facade:labVibrate' "$facade_tmp/lab-gen/native.c" \
   && grep -q 'facades=3 facadeNames=labDeviceInfo,labVibrate,labPlay' "$facade_tmp/lab-gen/native.c" \
   && grep -q 'handleFacadeRequest(parts)' "$facade_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'object LaghuFacade' "$facade_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'Build.MANUFACTURER' "$facade_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'Build.MODEL' "$facade_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'VibrationEffect.createOneShot' "$facade_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'nativeSetRFacade(LaghuFacade.labDeviceInfo(this))' "$facade_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'nativeSetRFacadeVibrate(LaghuFacade.labVibrate(this, ms))' "$facade_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'android.permission.VIBRATE' "$facade_tmp/lab-gen/AndroidManifest.xml" \
   && [ "$(grep -c 'android.permission.VIBRATE' "$facade_tmp/lab-gen/AndroidManifest.xml")" = "1" ] \
   && echo "$facade_effects" | grep -q 'facade labDeviceInfo into=rFacade \[facade\]' \
   && echo "$facade_effects" | grep -q 'facade labVibrate into=rFacadeVibrate permission=android.permission.VIBRATE \[facade, io\]' \
   && echo "$facade_effects" | grep -q 'screen.handler InteropSection \[facade, ffi, io\]' \
   && echo "$facade_effects" | grep -q 'screen.draw InteropSection \[\]' \
   && grep -q 'galleryCodes=101' "$facade_tmp/build-report.txt" \
   && grep -q 'versionCode="58"' "$facade_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'versionName="0.31.0"' "$facade_tmp/lab-gen/AndroidManifest.xml" \
   && ! grep -q 'LaghuFacade' "$facade_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q 'LaghuFacade' "$facade_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q 'handleFacadeRequest' "$facade_tmp/hello-gen/MainActivity.kt" \
   && ! grep -q 'handleFacadeRequest' "$facade_tmp/weather-gen/MainActivity.kt" \
   && ! grep -q 'laghu_facade_' "$facade_tmp/hello-gen/native.c" \
   && ! grep -q 'laghu_facade_' "$facade_tmp/weather-gen/native.c" \
   && ! grep -q 'VIBRATE' "$facade_tmp/hello-gen/AndroidManifest.xml" \
   && ! grep -q 'VIBRATE' "$facade_tmp/weather-gen/AndroidManifest.xml" \
   && ! grep -q 'uses-permission' "$facade_tmp/hello-gen/AndroidManifest.xml" \
   && grep -q 'laghustate1:9aaeda4f4e286ca0' "$facade_tmp/weather-gen/native.c"; then
    echo "ok   phase 1.5 facade extension points (bridge+dispatch+slot, hello/weather excluded)"
else
    echo "FAIL phase 1.5 facade extension points"; fail=1
fi
rm -rf "$facade_tmp"

# Phase 1.4 host size diet: build.sh R8-tree-shakes the Kotlin
# stdlib (no obfuscation, proto+native kept), guards manifest
# components/JNI in the shrunk dex, prints a largest-contributor
# size report; compiler build report + Lab toolchain carry the
# hostShrink=r8 constant (final dex/apk bytes measured in
# build.sh, never faked in-app). Static greps only here — the
# APK builds are proven by running build.sh itself (run_tests
# --apk builds weather through the same path).
diet_tmp="$(mktemp -d)"
"$LAGHU" build examples/lab.laghu -o "$diet_tmp/lab-gen" > "$diet_tmp/build-report.txt"
if grep -q 'com.android.tools.r8.R8' build.sh \
   && grep -q 'keep class $PKG.\*\*' build.sh \
   && grep -q 'native <methods>' build.sh \
   && grep -q 'dontobfuscate' build.sh \
   && grep -q 'min-api 29' build.sh \
   && grep -q 'size report' build.sh \
   && grep -q 'kotlinClassesRetained=' build.sh \
   && grep -q 'R8 shrink dropped manifest component' build.sh \
   && ! grep -q '"$BT/d8"' build.sh \
   && grep -q 'hostShrink=r8' "$diet_tmp/build-report.txt" \
   && grep -q 'hostShrink=r8' "$diet_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'dex/apkBytes in build.sh size report' "$diet_tmp/lab-gen/MainActivity.kt" \
   && grep -q 'Host size diet' examples/lab.laghu \
   && grep -q 'versionCode="58"' "$diet_tmp/lab-gen/AndroidManifest.xml" \
   && grep -q 'versionName="0.31.0"' "$diet_tmp/lab-gen/AndroidManifest.xml"; then
    echo "ok   phase 1.4 host size diet wiring (R8 keep rules + size report + Lab constant)"
else
    echo "FAIL phase 1.4 host size diet wiring"; fail=1
fi
rm -rf "$diet_tmp"

# Stable debug signing + per-seam size accounting (2026-12-20):
# no keystore generated into the tree, persistent-home/secret
# routes present, fingerprint printed, seam lines in size report,
# Lab native cap labelled at its measured size.
if grep -q 'LAGHU_DEBUG_KEYSTORE_B64' build.sh \
   && grep -q '.android/debug.keystore' build.sh \
   && grep -q 'adopted-legacy-build-keystore' build.sh \
   && grep -q 'certSha256=' build.sh \
   && ! grep -q 'genkeypair -keystore build/debug.keystore' build.sh \
   && grep -q 'seamNativeBytes' build.sh \
   && grep -q 'seamGenBytes' build.sh \
   && grep -q 'native-symbols.txt' build.sh \
   && grep -q 'nativeLibCapKb = 368' examples/lab.laghu \
   && grep -q 'laghu-debug-keystore-v1' .github/workflows/extframe-bench.yml; then
    echo "ok   stable debug signing + per-seam size accounting wiring"
else
    echo "FAIL stable debug signing + per-seam size accounting wiring"; fail=1
fi

# Build slice: deps.txt transitive resolution + deps.lock,
# AAR jni/assets packaging, signing-identity proof. Fully
# offline: a synthetic file:// Maven repo, synthetic AARs, and a
# synthetic APK signing block, all in a temp dir. The real
# extframe resolution and two-build identity assertion run in
# .github/workflows/extframe-bench.yml.
slice_tmp="$(mktemp -d)"
slice_ok=1
python3 - "$slice_tmp" <<'PYEOF_SLICE'
import hashlib, io, os, struct, sys, zipfile
tmp = sys.argv[1]
repo = os.path.join(tmp, "repo")
def pom(g, a, v, packaging="jar", deps=()):
    dep_xml = ""
    for d in deps:
        dep_xml += "<dependency><groupId>%s</groupId><artifactId>%s</artifactId>" % (d["g"], d["a"])
        if d.get("v"): dep_xml += "<version>%s</version>" % d["v"]
        if d.get("type"): dep_xml += "<type>%s</type>" % d["type"]
        if d.get("scope"): dep_xml += "<scope>%s</scope>" % d["scope"]
        if d.get("optional"): dep_xml += "<optional>true</optional>"
        if d.get("exclusions"):
            dep_xml += "<exclusions>" + "".join(
                "<exclusion><groupId>%s</groupId><artifactId>%s</artifactId></exclusion>" % e
                for e in d["exclusions"]) + "</exclusions>"
        dep_xml += "</dependency>"
    return ('<?xml version="1.0"?><project xmlns="http://maven.apache.org/POM/4.0.0">'
            "<modelVersion>4.0.0</modelVersion><groupId>%s</groupId>"
            "<artifactId>%s</artifactId><version>%s</version>"
            "<packaging>%s</packaging><dependencies>%s</dependencies></project>"
            % (g, a, v, packaging, dep_xml)).encode()
def artifact(g, a, v, ext, data, pom_data):
    d = os.path.join(repo, g.replace(".", "/"), a, v)
    os.makedirs(d, exist_ok=True)
    open(os.path.join(d, "%s-%s.%s" % (a, v, ext)), "wb").write(data)
    open(os.path.join(d, "%s-%s.pom" % (a, v)), "wb").write(pom_data)
    return len(data), hashlib.sha256(data).hexdigest()
def jar_bytes(name):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr(name, b"class-bytes")
    return buf.getvalue()
def aar_bytes(extra):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("classes.jar", jar_bytes("Root.class"))
        z.writestr("AndroidManifest.xml",
                   '<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.root"/>')
        for name, data in extra.items():
            z.writestr(name, data)
    return buf.getvalue()
# root (aar, explicit) -> trans (excl. secret), conflict 1.0,
# optional, test-scope, kotlin-stdlib, listenablefuture, guava.
root_aar = aar_bytes({
    "jni/arm64-v8a/libroot.so": b"\x7fELF-fake-arm64-so",
    "jni/x86_64/libroot.so": b"\x7fELF-fake-x86-so",
    "assets/root/data.txt": b"root-asset",
})
root_size, root_sha = artifact("com.example", "root", "1.0", "aar", root_aar, pom(
    "com.example", "root", "1.0", "aar", deps=[
        dict(g="com.example", a="trans", v="2.0", type="jar",
             exclusions=[("com.example", "secret")]),
        dict(g="com.example", a="conflict", v="1.0"),
        dict(g="com.example", a="optional-dep", v="1.0", optional=True),
        dict(g="com.example", a="test-dep", v="1.0", scope="test"),
        dict(g="org.jetbrains.kotlin", a="kotlin-stdlib", v="1.9.0"),
        dict(g="com.google.guava", a="listenablefuture", v="1.0"),
        dict(g="com.google.guava", a="guava", v="1.0"),
    ]))
guava_size, guava_sha = artifact("com.google.guava", "guava", "1.0", "jar",
    jar_bytes("Guava.class"), pom("com.google.guava", "guava", "1.0"))
artifact("com.example", "trans", "2.0", "jar", jar_bytes("Trans.class"),
    pom("com.example", "trans", "2.0", deps=[
        dict(g="com.example", a="conflict", v="2.0"),
        dict(g="com.example", a="secret", v="1.0"),
    ]))
for v in ("1.0", "2.0"):
    artifact("com.example", "conflict", v, "jar",
             jar_bytes("Conflict%s.class" % v),
             pom("com.example", "conflict", v))
for g, a in (("com.example", "secret"), ("com.example", "optional-dep"),
             ("com.example", "test-dep"),
             ("org.jetbrains.kotlin", "kotlin-stdlib"),
             ("com.google.guava", "listenablefuture")):
    v = "1.9.0" if a == "kotlin-stdlib" else "1.0"
    artifact(g, a, v, "jar", jar_bytes("X.class"), pom(g, a, v))
open(os.path.join(tmp, "deps.txt"), "w").write(
    "# synthetic roots\n"
    "com.example:root:1.0 aar %d sha256=%s\n"
    "com.google.guava:guava:1.0 jar %d sha256=%s\n"
    % (root_size, root_sha, guava_size, guava_sha))
# Second AAR: identical asset (dedupe) and a conflicting variant.
open(os.path.join(tmp, "same.aar"), "wb").write(aar_bytes({
    "assets/root/data.txt": b"root-asset"}))
open(os.path.join(tmp, "conflict.aar"), "wb").write(aar_bytes({
    "assets/root/data.txt": b"different-asset"}))
# Synthetic APKs with a v2 signing block around fake certs.
def signed_apk(path, cert):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("classes.dex", b"dex-bytes")
        z.writestr("lib/arm64-v8a/liblaghuapp.so", b"native")
    data = buf.getvalue()
    eocd = data.rfind(b"PK\x05\x06")
    cd_off = struct.unpack_from("<I", data, eocd + 16)[0]
    def lp(b): return struct.pack("<I", len(b)) + b
    digests = lp(struct.pack("<I", 0x103) + lp(b"\x00" * 32))
    certs = lp(cert)
    signed_data = lp(digests) + lp(certs) + lp(b"")
    signer_body = lp(signed_data) + lp(b"sig") + lp(b"pubkey")
    value = lp(lp(signer_body))
    pair = struct.pack("<Q", len(value) + 4) + struct.pack("<I", 0x7109871a) + value
    block_size = len(pair) + 24
    block = struct.pack("<Q", block_size) + pair + \
        struct.pack("<Q", block_size) + b"APK Sig Block 42"
    out = data[:cd_off] + block + data[cd_off:]
    out = out[:eocd + len(block) + 16] + \
        struct.pack("<I", cd_off + len(block)) + out[eocd + len(block) + 20:]
    open(path, "wb").write(out)
    return hashlib.sha256(cert).hexdigest()
fp = signed_apk(os.path.join(tmp, "a.apk"), b"fake-cert-der")
signed_apk(os.path.join(tmp, "b.apk"), b"fake-cert-der")
signed_apk(os.path.join(tmp, "c.apk"), b"other-cert-der")
open(os.path.join(tmp, "cert-fp.txt"), "w").write(fp)
PYEOF_SLICE
slice_resolve() {
    LAGHU_DEPS_REPOS="file://$slice_tmp/repo" ./build.sh --resolve-deps \
        "$slice_tmp/deps.txt" --cache "$slice_tmp/cache" \
        --list "$slice_tmp/list.txt" --lock-out "$slice_tmp/deps.lock" "$@"
}
slice_resolve > "$slice_tmp/resolve.log" 2>&1 || slice_ok=0
grep -q 'com.example:trans:2.0 .* origin=transitive' "$slice_tmp/deps.lock" || slice_ok=0
grep -q 'com.example:conflict:2.0 ' "$slice_tmp/deps.lock" || slice_ok=0
grep -q 'com.example:conflict:1.0 ' "$slice_tmp/deps.lock" && slice_ok=0
grep -Eq 'secret|optional-dep|test-dep|kotlin-stdlib|listenablefuture' "$slice_tmp/deps.lock" && slice_ok=0
grep -q 'roots=2 transitive=2 total=4' "$slice_tmp/resolve.log" || slice_ok=0
# Verify reproduces; a tampered lock and a tampered root pin fail.
slice_resolve --verify-lock "$slice_tmp/deps.lock" > /dev/null 2>&1 || slice_ok=0
sed 's/sha256=./sha256=0/' "$slice_tmp/deps.lock" > "$slice_tmp/bad.lock"
slice_resolve --verify-lock "$slice_tmp/bad.lock" > /dev/null 2>&1 && slice_ok=0
# Offline from cache only (repos unreachable) still verifies.
LAGHU_DEPS_REPOS="file:///nonexistent" ./build.sh --resolve-deps \
    "$slice_tmp/deps.txt" --cache "$slice_tmp/cache" --offline \
    --verify-lock "$slice_tmp/deps.lock" > /dev/null 2>&1 || slice_ok=0
# AAR jni/assets: arm64 packaged, x86_64 labelled skipped,
# identical asset dedupes, conflicting asset is a hard error.
grep -v '^#' "$slice_tmp/list.txt" | grep '\.aar$' > "$slice_tmp/aars.txt"
echo "$slice_tmp/same.aar" >> "$slice_tmp/aars.txt"
./build.sh --dep-extras --list "$slice_tmp/aars.txt" \
    --work "$slice_tmp/work" > "$slice_tmp/extras.log" 2>&1 || slice_ok=0
grep -q '^lib/arm64-v8a/libroot.so sha256=' "$slice_tmp/work/dep-jni.txt" || slice_ok=0
grep -q 'x86_64' "$slice_tmp/work/dep-jni.txt" && slice_ok=0
grep -q 'skippedOtherAbi=1' "$slice_tmp/extras.log" || slice_ok=0
grep -q '^assets/root/data.txt sha256=' "$slice_tmp/work/dep-assets.txt" || slice_ok=0
cp "$slice_tmp/a.apk" "$slice_tmp/pack.apk"
./build.sh --dep-extras --work "$slice_tmp/work" \
    --into-apk "$slice_tmp/pack.apk" > /dev/null 2>&1 || slice_ok=0
unzip -l "$slice_tmp/pack.apk" | grep -q 'lib/arm64-v8a/libroot.so' || slice_ok=0
unzip -l "$slice_tmp/pack.apk" | grep -q 'assets/root/data.txt' || slice_ok=0
echo "$slice_tmp/conflict.aar" >> "$slice_tmp/aars.txt"
./build.sh --dep-extras --list "$slice_tmp/aars.txt" \
    --work "$slice_tmp/work2" > /dev/null 2>&1 && slice_ok=0
# Signing proof: same cert passes install-over + expected pin,
# different cert fails, wrong expected pin fails.
slice_fp="$(cat "$slice_tmp/cert-fp.txt")"
./build.sh --check-signing "$slice_tmp/a.apk" "$slice_tmp/b.apk" \
    --expected-sha256 "$slice_fp" > "$slice_tmp/sign.log" 2>&1 || slice_ok=0
grep -q 'installOverIdentity=PASS' "$slice_tmp/sign.log" || slice_ok=0
./build.sh --check-signing "$slice_tmp/a.apk" "$slice_tmp/c.apk" \
    > /dev/null 2>&1 && slice_ok=0
./build.sh --check-signing "$slice_tmp/a.apk" \
    --expected-sha256 0000000000000000000000000000000000000000000000000000000000000000 \
    > /dev/null 2>&1 && slice_ok=0
# Cross-check the parser against apksigner on a real APK when
# both are present; labelled skip otherwise (fresh clone).
slice_bt="$(ls -d "$HOME"/workspace/tools/android-sdk/build-tools/*/ 2>/dev/null | sort -V | tail -1)"
if [ -n "$slice_bt" ] && [ -f build/lab.apk ] && command -v java > /dev/null 2>&1; then
    slice_real="$(./build.sh --check-signing build/lab.apk 2>/dev/null | sed -n 's/.*certSha256=\([0-9a-f]*\).*/\1/p')"
    slice_apk="$("$slice_bt/apksigner" verify --print-certs build/lab.apk 2>/dev/null | sed -n 's/.*SHA-256 digest: \([0-9a-f]*\).*/\1/p' | head -1)"
    [ -n "$slice_real" ] && [ "$slice_real" = "$slice_apk" ] || slice_ok=0
else
    echo "note signing parser/apksigner cross-check skipped (no SDK java or build/lab.apk; labelled)"
fi
# Wiring: lock modes, no keystore tracked in CI, two-build proof.
grep -q 'LAGHU_DEPS_LOCK' build.sh || slice_ok=0
grep -q 'git ls-files' .github/workflows/extframe-bench.yml || slice_ok=0
grep -q 'git ls-files' .github/workflows/ci.yml || slice_ok=0
grep -q 'install-over identity' .github/workflows/extframe-bench.yml || slice_ok=0
grep -q 'LAGHU_DEPS_LOCK: verify' .github/workflows/extframe-bench.yml || slice_ok=0
grep -q '^\*\.keystore$' .gitignore || slice_ok=0
if [ "$slice_ok" = "1" ]; then
    echo "ok   deps transitive+lock, AAR jni/assets, signing identity (offline fixtures)"
else
    echo "FAIL deps transitive+lock / AAR jni/assets / signing identity slice"
    cat "$slice_tmp/resolve.log" "$slice_tmp/extras.log" "$slice_tmp/sign.log" 2>/dev/null
    fail=1
fi
rm -rf "$slice_tmp"

# Phase 2 (0.16.1): dev hot reload surface, history/replay, preview
# PNG, memory scenario protocol alignment, generated docs, testing
# story (property/fuzz/snapshot/replay-deterministic).
p2_tmp="$(mktemp -d)"
"$LAGHU" build --dev examples/lab.laghu -o "$p2_tmp/lab-dev" > "$p2_tmp/dev-report.txt"
"$LAGHU" build examples/weather.laghu -o "$p2_tmp/weather-gen" > /dev/null
"$LAGHU" build examples/hello.laghu -o "$p2_tmp/hello-gen" > /dev/null
"$LAGHU" docs -o "$p2_tmp/docs" > /dev/null
if grep -q 'ReloadActivity' "$p2_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'android:process=":reload"' "$p2_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'taskAffinity="app.laghu.proto.reload"' "$p2_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'launchMode="singleTop"' "$p2_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'setExecutable(true, false)' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'OsConstants.O_CREAT' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'catch (e: Throwable)' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'reloadLoadError' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'FLAG_ACTIVITY_CLEAR_TOP' "$p2_tmp/lab-dev/MainActivity.kt" \
   && ! grep -q '/data/user/0/app.laghu.proto/files/laghu-reload' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'nativeReloadProbe' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'devReload=true' "$p2_tmp/dev-report.txt" \
   && ! grep -q 'ReloadActivity' "$p2_tmp/weather-gen/AndroidManifest.xml" \
   && ! grep -q 'ReloadActivity' "$p2_tmp/hello-gen/AndroidManifest.xml" \
   && grep -q 'stages=coldStart,idle,list10kLoaded,animation10s,afterGc' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'forcedGc=false' "$p2_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'recordHistory' "$p2_tmp/lab-dev/MainActivity.kt" \
   && test -s "$p2_tmp/docs/ERROR-CODES.md" \
   && test -s "$p2_tmp/docs/COOKBOOK.md" \
   && test -s "$p2_tmp/docs/VERSIONING.md" \
   && LAGHU="$LAGHU" python3 tests/phase2_tests.py > "$p2_tmp/phase2.txt" 2>&1; then
    echo "ok   phase 2 hot-reload/history/memory-protocol/docs/testing wiring"
    cat "$p2_tmp/phase2.txt"
else
    echo "FAIL phase 2 wiring"; cat "$p2_tmp/phase2.txt" 2>/dev/null; fail=1
fi
rm -rf "$p2_tmp"


# 0.16.1 crash regression: state never in savedInstanceState/extras.
crash_tmp="$(mktemp -d)"
"$LAGHU" build --dev examples/lab.laghu -o "$crash_tmp/lab-dev" > /dev/null
if grep -q 'laghuStateInFile' "$crash_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'LaghuStateStore' "$crash_tmp/lab-dev/MainActivity.kt" \
   && ! grep -q 'outState.putString("state"' "$crash_tmp/lab-dev/MainActivity.kt" \
   && ! grep -q 'putExtra(Intent.EXTRA_TEXT, text)' "$crash_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'handover=private-files extras=marker-only' "$crash_tmp/lab-dev/MainActivity.kt"; then
    echo "ok   0.16.1 no state in Binder parcels (savedInstanceState/extras)"
else
    echo "FAIL 0.16.1 binder parcel regression"; fail=1
fi
rm -rf "$crash_tmp"

# Phase 2.6 (0.17.0): history chain fix + diet, breakdown, matched app.
p26_tmp="$(mktemp -d)"
"$LAGHU" build --dev examples/lab.laghu -o "$p26_tmp/lab-dev" > /dev/null
"$LAGHU" build examples/matched.laghu -o "$p26_tmp/matched-gen" > /dev/null
"$LAGHU" check examples/matched.laghu > /dev/null
if grep -q 'versionName="0.31.0"' "$p26_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'raf.channel.lock()' "$p26_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'fullStateCapBytes=16384' "$p26_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'summary.graphics' "$p26_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'verdictRetentionCap=1000' "$p26_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'isScrollingCacheEnabled = false' "$p26_tmp/lab-dev/MainActivity.kt" \
   && ! grep -q 'historySeq' "$p26_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'Laghu Matched' "$p26_tmp/matched-gen/AndroidManifest.xml" \
   && grep -q 'stages=coldStart,idle,list10kLoaded,animation10s,afterGc' "$p26_tmp/matched-gen/MainActivity.kt" \
   && ! grep -q 'uses-permission' "$p26_tmp/matched-gen/AndroidManifest.xml"; then
    echo "ok   phase 2.6 memory diet/history-chain/matched wiring"
else
    echo "FAIL phase 2.6 wiring"; fail=1
fi
rm -rf "$p26_tmp"

# 0.17.1 crash fix: nativeLabAllocStats symbol for memoryScenario apps
# (Matched), Throwable guard, declared-vs-defined audit surface.
audit_tmp="$(mktemp -d)"
"$LAGHU" build examples/matched.laghu -o "$audit_tmp/matched-gen" > /dev/null
"$LAGHU" build examples/hello.laghu -o "$audit_tmp/hello-gen" > /dev/null
if grep -q 'versionName="0.31.0"' "$audit_tmp/matched-gen/AndroidManifest.xml" \
   && grep -q 'external fun nativeLabAllocStats' "$audit_tmp/matched-gen/MainActivity.kt" \
   && grep -q 'Java_app_laghu_proto_MainActivity_nativeLabAllocStats(' "$audit_tmp/matched-gen/native.c" \
   && grep -q 'external fun nativeLabClearItems' "$audit_tmp/matched-gen/MainActivity.kt" \
   && grep -q 'Java_app_laghu_proto_MainActivity_nativeLabClearItems(' "$audit_tmp/matched-gen/native.c" \
   && grep -q 'Java_app_laghu_proto_LaghuBridge_nativeSerialize(' "$audit_tmp/hello-gen/native.c" \
   && grep -q 'catch (e: Throwable)' "$audit_tmp/matched-gen/MainActivity.kt" \
   && grep -q 'PARTIAL allocStats=unavailable' "$audit_tmp/matched-gen/MainActivity.kt"; then
    echo "ok   0.17.1 native extern audit (declared vs defined)"
else
    echo "FAIL 0.17.1 native extern audit"; fail=1
fi
rm -rf "$audit_tmp"

# 0.18.0 crash fix: JNI state confinement. Host calls JNI from UI +
# executor threads; every JNI entry point holds recursive mutex.
# Race harness: Lab-migrated Matched state + 10k + concurrent
# serialize/clear/ensure/allocStats/setters/rows, O2 + ASan/UBSan.
race_tmp="$(mktemp -d)"
"$LAGHU" build examples/matched.laghu -o "$race_tmp/matched-gen" > /dev/null
if grep -q 'PTHREAD_MUTEX_RECURSIVE' "$race_tmp/matched-gen/native.c" \
   && grep -q 'char rMemAfterGc\[1024\]' "$race_tmp/matched-gen/native.c" \
   && grep -q 'verdictRetentionCap=1000' "$race_tmp/matched-gen/MainActivity.kt" \
   && cc -std=c11 -O2 -Wall -Wextra -Wno-unused-function -I tests -I tests/jni_stub \
        -DLAGHU_NATIVE_C="\"$race_tmp/matched-gen/native.c\"" \
        -o "$race_tmp/jni_race" tests/jni_race_harness.c -pthread \
   && "$race_tmp/jni_race" > "$race_tmp/race.txt" 2>&1 \
   && cc -std=c11 -g -O1 -Wall -Wextra -Wno-unused-function \
        -fsanitize=address,undefined -I tests -I tests/jni_stub \
        -DLAGHU_NATIVE_C="\"$race_tmp/matched-gen/native.c\"" \
        -o "$race_tmp/jni_race_asan" tests/jni_race_harness.c -pthread \
   && "$race_tmp/jni_race_asan" >> "$race_tmp/race.txt" 2>&1 \
   && grep -q 'JNI RACE HARNESS PASSED' "$race_tmp/race.txt"; then
    echo "ok   0.18.0 JNI race harness (O2 + ASan/UBSan, Lab-migrated Matched)"
else
    echo "FAIL 0.18.0 JNI race harness"; cat "$race_tmp/race.txt" 2>/dev/null; fail=1
fi
rm -rf "$race_tmp"

# Phase 3 (0.18.0): Laghu Library first real app — SAF tree scan
# metadata only, Atomic explicit-intent launch + chooser fallback,
# grid/select/cover, interning import, no permissions.
p3_tmp="$(mktemp -d)"
"$LAGHU" build examples/library.laghu -o "$p3_tmp/library-gen" > /dev/null
"$LAGHU" build --dev examples/lab.laghu -o "$p3_tmp/lab-dev" > /dev/null
if grep -q 'versionName="0.31.0"' "$p3_tmp/library-gen/AndroidManifest.xml" \
   && grep -q 'versionCode="58"' "$p3_tmp/library-gen/AndroidManifest.xml" \
   && grep -q 'Laghu Library' "$p3_tmp/library-gen/AndroidManifest.xml" \
   && ! grep -q 'uses-permission' "$p3_tmp/library-gen/AndroidManifest.xml" \
   && grep -q 'ACTION_OPEN_DOCUMENT_TREE' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'takePersistableUriPermission' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'buildChildDocumentsUriUsingTree' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'extensions=gba,gb,gbc,zip,7z' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'setClassName("app.atomic", "app.atomic.MainActivity")' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'fallback=chooser' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'GridView' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'setOnItemClickListener' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'cover: placeholder' "$p3_tmp/library-gen/MainActivity.kt" \
   && grep -q 'nativeImportLibrary' "$p3_tmp/library-gen/native.c" \
   && grep -q 'internedSystems=' "$p3_tmp/library-gen/native.c" \
   && grep -q 'romBytesRead=0' "$p3_tmp/library-gen/native.c" \
   && grep -Fq '"\x02" "cover:%s"' "$p3_tmp/library-gen/native.c" \
   && ! grep -Fq '"\x02cover:' "$p3_tmp/library-gen/native.c" \
   && grep -q 'PASS library surface' "$p3_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'galleryCodes=101' "$p3_tmp/lab-dev/MainActivity.kt"; then
    echo "ok   phase 3 library wiring (SAF/Atomic/grid/cover/interning)"
else
    echo "FAIL phase 3 library wiring"; fail=1
fi
rm -rf "$p3_tmp"


# Phase 3 remainder slice 1 (0.20.0): memory machinery + trim + pooling
p33_tmp=$(mktemp -d)
"$LAGHU" build --dev examples/lab.laghu -o "$p33_tmp/lab-dev" > /dev/null
"$LAGHU" build examples/library.laghu -o "$p33_tmp/library-gen" > /dev/null
"$LAGHU" build examples/hello.laghu -o "$p33_tmp/hello-gen" > /dev/null
if grep -q 'labMemoryMachinery' "$p33_tmp/lab-dev/native.c" \
   && grep -q 'soaStored=true' "$p33_tmp/lab-dev/native.c" \
   && grep -q 'zeroCopyCopies=0' "$p33_tmp/lab-dev/native.c" \
   && grep -q 'M_PURGE' "$p33_tmp/lab-dev/native.c" \
   && grep -q 'onTrimMemory' "$p33_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'trimMemoryNow' "$p33_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'poolReused' "$p33_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'loadCoverAsync' "$p33_tmp/library-gen/MainActivity.kt" \
   && grep -q 'nativeTrimMemory' "$p33_tmp/hello-gen/native.c" \
   && ! grep -q 'LaghuCanvasView' "$p33_tmp/hello-gen/MainActivity.kt" \
   && "$LAGHU" check --explain-layout examples/library.laghu 2>/dev/null | grep -c 'soaColumns=stored' > /dev/null; then
    echo "ok   phase 3.3 memory machinery/trim/pool/async-cover wiring"
else
    echo "FAIL phase 3.3 memory machinery wiring"; fail=1
fi
rm -rf "$p33_tmp"


# Phase 3 remainder slice 2 (0.20.0): tracker utility app + form factors
p34_tmp=$(mktemp -d)
"$LAGHU" build examples/tracker.laghu -o "$p34_tmp/tracker-gen" > /dev/null
"$LAGHU" build --dev examples/lab.laghu -o "$p34_tmp/lab-dev" > /dev/null
if grep -q 'versionName="0.31.0"' "$p34_tmp/tracker-gen/AndroidManifest.xml" \
   && grep -q 'POST_NOTIFICATIONS' "$p34_tmp/tracker-gen/AndroidManifest.xml" \
   && ! grep -q 'ACCESS_NETWORK_STATE' "$p34_tmp/tracker-gen/AndroidManifest.xml" \
   && grep -q 'LEANBACK_LAUNCHER' "$p34_tmp/tracker-gen/AndroidManifest.xml" \
   && grep -q 'laghu_builtin_todayDay' "$p34_tmp/tracker-gen/native.c" \
   && grep -q 'class LaghuRefreshJob' "$p34_tmp/tracker-gen/MainActivity.kt" \
   && grep -q 'onItemSelectedListener' "$p34_tmp/tracker-gen/MainActivity.kt" \
   && grep -q 'formFactor=' "$p34_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'PASS tracker surface' "$p34_tmp/lab-dev/MainActivity.kt"; then
    echo "ok   phase 3.4 tracker/form-factor wiring"
else
    echo "FAIL phase 3.4 tracker/form-factor wiring"; fail=1
fi
rm -rf "$p34_tmp"


# Phase 3 consolidation (0.21.0): SoA stored layout + error paths + cover counters
p35_tmp=$(mktemp -d)
"$LAGHU" build --dev examples/lab.laghu -o "$p35_tmp/lab-dev" > /dev/null
"$LAGHU" build examples/library.laghu -o "$p35_tmp/library-gen" > /dev/null
"$LAGHU" build examples/tracker.laghu -o "$p35_tmp/tracker-gen" > /dev/null
if grep -q 'versionName="0.31.0"' "$p35_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'versionCode="58"' "$p35_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'value\[32\]' "$p35_tmp/lab-dev/native.c" \
   && grep -q 'LaghuPVLabItem_scan_value' "$p35_tmp/lab-dev/native.c" \
   && grep -q 'labSoaStored' "$p35_tmp/lab-dev/native.c" \
   && grep -q 'coverUri\[32\]' "$p35_tmp/library-gen/native.c" \
   && grep -q 'revokedGrant=true' "$p35_tmp/library-gen/MainActivity.kt" \
   && grep -q 'atomicMissing=true' "$p35_tmp/library-gen/MainActivity.kt" \
   && grep -q 'coverDecodeFailures' "$p35_tmp/library-gen/MainActivity.kt" \
   && grep -q 'coverStats' "$p35_tmp/library-gen/MainActivity.kt" \
   && grep -q 'emptySearch' "$p35_tmp/library-gen/native.c" \
   && grep -q 'emptyExport' "$p35_tmp/tracker-gen/native.c" \
   && grep -q 'emptySearch' "$p35_tmp/tracker-gen/native.c" \
   && "$LAGHU" check --explain-layout examples/library.laghu 2>/dev/null | grep -c 'storage=soa-columns' > /dev/null; then
    echo "ok   phase 3 consolidation SoA/error-path/cover wiring"
else
    echo "FAIL phase 3 consolidation wiring"; fail=1
fi
rm -rf "$p35_tmp"


# Phase 4 (0.22.0): generics, Result/Option, modules, IME/a11y, security
for pair in "bad-generic-decl E3401" "bad-generic-op E3402" "bad-generic-infer E3403" \
            "bad-result-when E3501" "bad-result-propagate E3502" "bad-result-state E3503" \
            "bad-import-cycle E3701" "bad-module-private E3702" "bad-import-missing E3703" \
            "bad-cleartext E3801" "bad-ime-arg E3901" "bad-a11y-action E3902"; do
    set -- $pair; expect_code "examples/$1.laghu" "$2"
done
p4_tmp=$(mktemp -d)
"$LAGHU" build --dev examples/lab.laghu -o "$p4_tmp/lab-dev" > "$p4_tmp/build-report.txt"
if grep -q 'versionName="0.31.0"' "$p4_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'usesCleartextTraffic="false"' "$p4_tmp/lab-dev/AndroidManifest.xml" \
   && grep -q 'laghu_labIdentity_int' "$p4_tmp/lab-dev/native.c" \
   && ! grep -q 'LaghuBox' "$p4_tmp/lab-dev/native.c" \
   && grep -q 'laghu_labDoubled_int' "$p4_tmp/lab-dev/native.c" \
   && grep -q 'LaghuResult laghu_labParseCount' "$p4_tmp/lab-dev/native.c" \
   && grep -q 'labTriple' "$p4_tmp/lab-dev/native.c" \
   && grep -q 'AUTOFILL_HINT_EMAIL_ADDRESS' "$p4_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'getComposingSpanStart' "$p4_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'accessibilityLiveRegion' "$p4_tmp/lab-dev/MainActivity.kt" \
   && grep -q 'modules files=3 vendored=1' "$p4_tmp/build-report.txt" \
   && grep -q 'security exported=' "$p4_tmp/build-report.txt" \
   && "$LAGHU" check --security examples/lab.laghu 2>/dev/null | grep -c 'cleartext=refused' > /dev/null; then
    echo "ok   phase 4 generics/result/modules/ime/security wiring"
else
    echo "FAIL phase 4 wiring"; fail=1
fi
rm -rf "$p4_tmp"

# Phase 4 consolidation (0.24.0): verdict distinctness wiring,
# declared IME/a11y counters, vendored cap verdict, generic List<T>
# stored clones, Map<K, V> checker/codegen/host surface.
p24_tmp=$(mktemp -d)
"$LAGHU" build examples/lab.laghu -o "$p24_tmp/lab" > "$p24_tmp/build-report.txt"
"$LAGHU" build examples/weather.laghu -o "$p24_tmp/weather" > /dev/null
if grep -q 'vendored: verdict=PASS vendoredBytes=202 vendoredCapKb=1 capBytes=1024' "$p24_tmp/build-report.txt" \
   && grep -q 'budgetVendoredCapKb = 1L' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'declaredImeInputTypes = 1' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'declaredAutofillHints = 1' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'declaredImeActions = 1' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'declaredLiveRegions = 1' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'declaredCustomActions = 1' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'declaredFocusOrderNodes = 2' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'declaredSource=laghu-declarations' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'composition=keyboard-dependent' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'laghu_buf_append_escaped(&b, g_state.rGallery)' "$p24_tmp/lab/native.c" \
   && grep -q 'nativeGetRGallery()' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'nativeGetRLibrary()' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'nativeGetRTracker()' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'laghu_labListFirst_int(LaghuPVInt items)' "$p24_tmp/lab/native.c" \
   && grep -q 'laghu_labListFirst_str(LaghuPVStr items)' "$p24_tmp/lab/native.c" \
   && grep -q 'laghu_labListCount_int' "$p24_tmp/lab/native.c" \
   && grep -q 'LaghuPVMapEntry counts;' "$p24_tmp/lab/native.c" \
   && grep -q 'laghu_map_set_int(&state->counts' "$p24_tmp/lab/native.c" \
   && grep -q 'laghu_builtin_labMapVerdict' "$p24_tmp/lab/native.c" \
   && grep -q 'external fun nativeGetCounts(key: String): Long' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'external fun nativeGetCountsCount(): Int' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'external fun nativeGetLabels(key: String): String' "$p24_tmp/lab/MainActivity.kt" \
   && grep -q 'DYN_STATE_SCHEMA "laghustate1:9aaeda4f4e286ca0"' "$p24_tmp/weather/native.c" \
   && grep -q 'VENDORED_LINE' build.sh; then
    echo "ok   phase 4 consolidation verdict/ime/vendored/generic-list/map wiring"
else
    echo "FAIL phase 4 consolidation wiring"; fail=1
fi
rm -rf "$p24_tmp"

# Depth/win slices: specialize-first generic records, hashed Set,
# tuned hashed Map. Host harness runs Lab demos/verdicts O2 + ASan.
depth_tmp=$(mktemp -d)
# ffi_tmp was removed after the memory block; rebuild the Rust FFI lib.
rustc --edition=2021 -O -C panic=abort --crate-type staticlib \
    examples/rust_ffi.rs -o "$depth_tmp/librust_ffi.a" 2>/dev/null
DEPTH_FFI_LIBS="examples/lab_native.c $depth_tmp/librust_ffi.a -ldl -pthread -lm"
"$LAGHU" build examples/lab.laghu -o "$depth_tmp/lab" > /dev/null
"$LAGHU" build examples/weather.laghu -o "$depth_tmp/weather" > /dev/null
if grep -q 'versionName="0.31.0"' "$depth_tmp/lab/AndroidManifest.xml" \
   && grep -q 'versionCode="58"' "$depth_tmp/lab/AndroidManifest.xml" \
   && grep -q 'laghu_labIdentity_rec_labitem' "$depth_tmp/lab/native.c" \
   && grep -q 'laghu_labSame_rec_labitem' "$depth_tmp/lab/native.c" \
   && ! grep -q 'LaghuBox' "$depth_tmp/lab/native.c" \
   && grep -q 'laghu_labPick_rec_labitem(LabItem\* value)' "$depth_tmp/lab/native.c" \
   && grep -q 'laghu_labListFirst_rec_labitem(LaghuPVLabItem items)' "$depth_tmp/lab/native.c" \
   && grep -q 'LaghuPVStr tags;' "$depth_tmp/lab/native.c" \
   && grep -q 'LaghuPVInt numbers;' "$depth_tmp/lab/native.c" \
   && grep -q 'laghu_set_add_str(&state->tags' "$depth_tmp/lab/native.c" \
   && grep -q 'laghu_builtin_labSetVerdict' "$depth_tmp/lab/native.c" \
   && grep -q 'laghu_idx_lookup' "$depth_tmp/lab/native.c" \
   && grep -q 'g_set_hash_probes' "$depth_tmp/lab/native.c" \
   && grep -q 'contains=hashed-open-addressing' "$depth_tmp/lab/native.c" \
   && grep -q 'hashedEntries=10000' "$depth_tmp/lab/native.c" \
   && grep -q 'external fun nativeGetTags(v: String): Boolean' "$depth_tmp/lab/MainActivity.kt" \
   && grep -q 'external fun nativeGetTagsCount(): Int' "$depth_tmp/lab/MainActivity.kt" \
   && ! grep -q 'laghu_set_add' "$depth_tmp/weather/native.c" \
   && ! grep -q 'laghu_idx_lookup' "$depth_tmp/weather/native.c" \
   && cc -std=c11 -O2 -Wall -Wextra -Wno-unused-function \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$depth_tmp/lab/native.c\"" \
        -o "$depth_tmp/depth_harness" tests/depth_harness.c $DEPTH_FFI_LIBS \
   && "$depth_tmp/depth_harness" \
   && cc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
        -Wall -Wextra -Wno-unused-function \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$depth_tmp/lab/native.c\"" \
        -o "$depth_tmp/depth_harness_asan" tests/depth_harness.c $DEPTH_FFI_LIBS \
   && ASAN_OPTIONS=detect_leaks=0 "$depth_tmp/depth_harness_asan"; then
    echo "ok   win slice specialize-first/hashed-set/tuned-map harness (O2 + ASan)"
else
    echo "FAIL win slice wiring/harness"; fail=1
fi
rm -rf "$depth_tmp"

# Memcheck guard (0.30.1): record-local clone cleanup, string
# intrinsics, pow, sortWith, F64 exposed JNI. O2 + ASan/UBSan.
memcheck_tmp=$(mktemp -d)
rustc --edition=2021 -O -C panic=abort --crate-type staticlib \
    examples/rust_ffi.rs -o "$memcheck_tmp/librust_ffi.a" 2>/dev/null
"$LAGHU" build examples/lab.laghu -o "$memcheck_tmp/lab" > /dev/null
if grep -q 'laghu_rec_labitem_release(a)' "$memcheck_tmp/lab/native.c" \
   && grep -q 'nativeLabPowCheck' "$memcheck_tmp/lab/native.c" \
   && grep -q 'external fun nativeLabPowCheck(): Double' "$memcheck_tmp/lab/MainActivity.kt" \
   && grep -q 'laghu_builtin_foldCase' "$memcheck_tmp/lab/native.c" \
   && grep -q 'LaghuPVInt_sort_with' "$memcheck_tmp/lab/native.c" \
   && cc -std=c11 -O2 -Wall -Wextra -Wno-unused-function \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$memcheck_tmp/lab/native.c\"" \
        -o "$memcheck_tmp/memcheck" tests/memcheck_harness.c \
        examples/lab_native.c "$memcheck_tmp/librust_ffi.a" -ldl -pthread -lm \
   && "$memcheck_tmp/memcheck" \
   && cc -std=c11 -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all \
        -Wall -Wextra -Wno-unused-function \
        -I tests/jni_stub -DLAGHU_NATIVE_C="\"$memcheck_tmp/lab/native.c\"" \
        -o "$memcheck_tmp/memcheck_asan" tests/memcheck_harness.c \
        examples/lab_native.c "$memcheck_tmp/librust_ffi.a" -ldl -pthread -lm \
   && ASAN_OPTIONS=detect_leaks=0 "$memcheck_tmp/memcheck_asan"; then
    echo "ok   0.30.1 memcheck record-local cleanup harness (O2 + ASan)"
else
    echo "FAIL 0.30.1 memcheck harness"; fail=1
fi
rm -rf "$memcheck_tmp"

# Host benchmark shapes (0.30.3): index sortWith-state vs selection
# assignment, calculator one-crossing shape, in-place copied-node
# proof, Hangul recomposition. Correctness gated, timings printed.
if python3 tests/bench_0303.py "$LAGHU"; then
    echo "ok   0.30.3 bench index/calculator shapes + in-place proof (host)"
else
    echo "FAIL 0.30.3 bench shapes"; fail=1
fi

# Check timing (spec target: incremental check < 250ms)
start=$(date +%s%N)
"$LAGHU" check examples/weather.laghu >/dev/null
end=$(date +%s%N)
echo "check weather.laghu: $(( (end - start) / 1000000 ))ms"

if [ "${1:-}" = "--apk" ]; then
    ./build.sh examples/weather.laghu build/weather.apk || fail=1
fi

# GeckoView browser spike (0.24.0): facade-hosted engine surface.
br_tmp=$(mktemp -d)
./target/release/laghu build examples/browser.laghu -o "$br_tmp/browser-gen" >/dev/null 2>&1
if grep -q 'geckoview-arm64-v8a:162.0.20261214154921' "$br_tmp/browser-gen/engine.txt" \
   && grep -q 'org.mozilla.geckoview.GeckoView' "$br_tmp/browser-gen/MainActivity.kt" \
   && grep -q 'browserVerdict' "$br_tmp/browser-gen/MainActivity.kt" \
   && grep -q 'versionName="0.31.0"' "$br_tmp/browser-gen/AndroidManifest.xml" \
   && grep -q 'MODIFY_AUDIO_SETTINGS' "$br_tmp/browser-gen/AndroidManifest.xml" \
   && grep -q 'OnApplyWindowInsetsListener' build.sh \
   && grep -q 'androidx.core:core:1.19.1' geckoview-deps.txt \
   && grep -q 'media3-exoplayer:1.11.1' geckoview-deps.txt; then
  echo "ok browser spike surface (engine.txt, GeckoView host, verdict, manifest, 0.24.0 deps guard)"
else
  echo "FAIL browser spike surface"; fail=1
fi
rm -rf "$br_tmp"


# Phase 5 (0.25.0): own GPU renderer, CRT bench, thermal pacing.
p5_tmp=$(mktemp -d)
./target/release/laghu build examples/lab.laghu -o "$p5_tmp/lab" >/dev/null
./target/release/laghu build examples/crt.laghu -o "$p5_tmp/crt" >/dev/null
if grep -q 'LaghuGPU-GLES' "$p5_tmp/lab/MainActivity.kt" \
   && grep -q 'glDrawArrays' "$p5_tmp/lab/MainActivity.kt" \
   && grep -q 'RENDERMODE_WHEN_DIRTY' "$p5_tmp/lab/MainActivity.kt" \
   && grep -q 'LaghuHwuiCanvasView' "$p5_tmp/lab/MainActivity.kt" \
   && grep -q 'thermal10s' "$p5_tmp/lab/MainActivity.kt" \
   && grep -q 'versionName="0.31.0"' "$p5_tmp/lab/AndroidManifest.xml" \
   && grep -q 'crt\\t%d' "$p5_tmp/crt/native.c"; then
  echo "ok   phase 5 gpu renderer/crt/thermal wiring"
else
  echo "FAIL phase 5 wiring"; fail=1
fi
rm -rf "$p5_tmp"

# Phase 6.1 (0.26.0): expanded compiler fuzz corpus — deterministic
# seeded mutations/truncations of every example across check/fmt/
# preview/context, asserting no panic and no hang. Sanitizer
# harnesses above (state, collections, concurrency, memory/interop,
# JNI race: each O2 + ASan/UBSan; TSan labelled unavailable in this
# sandbox) remain the generated-C half of 6.1.
p6_tmp=$(mktemp -d)
if LAGHU="$LAGHU" python3 tests/phase6_tests.py > "$p6_tmp/phase6.txt" 2>&1; then
  cat "$p6_tmp/phase6.txt"
  echo "ok   phase 6 fuzz corpus (seeded mutations/truncations, no panic/hang)"
else
  echo "FAIL phase 6 fuzz corpus"; cat "$p6_tmp/phase6.txt"; fail=1
fi
rm -rf "$p6_tmp"

# Undefined-symbol shape matrix (0.30.2): taskless/widgetless/
# backgroundless/brain/enum/SAF/pad shapes compile+link generated
# native.c with --no-undefined (host stubs for JNI/Android only).
shape_tmp=$(mktemp -d)
shape_ok=1
for shape in hello brain lab; do
  ./target/release/laghu build examples/$shape.laghu -o "$shape_tmp/$shape" >/dev/null 2>&1 || shape_ok=0
done
cat > "$shape_tmp/safpad.laghu" <<'EOF'
record PadEvent { ended: Int, cancelled: Int, pointers: Int }
state S { safLine: String = "", padEnded: Int = 0, padCancelled: Int = 0, padPointers: Int = 0, batch: String = "" }
event safStatus: String into safLine
event padInput: PadEvent into pad
facade fun safCmd(cmd: String) -> String into safLine effects [io]
facade fun safProgress() -> Int into padEnded effects [io]
screen Main(state: S) { column { text(state.safLine) pad(label = "Pad", height = 180, bind = state.batch) { } } }
EOF
./target/release/laghu build "$shape_tmp/safpad.laghu" -o "$shape_tmp/safpad" >/dev/null 2>&1 || shape_ok=0
grep -q 'LaghuEvents.emitSafStatus' "$shape_tmp/safpad/MainActivity.kt" || shape_ok=0
grep -q 'LaghuEvents.emitPadInput' "$shape_tmp/safpad/MainActivity.kt" || shape_ok=0
grep -q 'class LaghuBrain' "$shape_tmp/brain/MainActivity.kt" || shape_ok=0
grep -q 'LAUNCHER' "$shape_tmp/brain/AndroidManifest.xml" && shape_ok=0
grep -q 'object LaghuEnums' "$shape_tmp/lab/MainActivity.kt" || shape_ok=0
grep -q -- '-lm' "$shape_tmp/lab/native-link.txt" || shape_ok=0
grep -q -- '-lm -ldl' build.sh || shape_ok=0
grep -q 'DT_NEEDED lacks libm' build.sh || shape_ok=0
grep -q 'unknown LabMode variant' "$shape_tmp/lab/MainActivity.kt" || shape_ok=0
cat > "$shape_tmp/stubs.c" <<'EOF'
long long labCrc32(const char* s) { (void)s; return 0; }
const char* labReverse(const char* s) { return s; }
long long laghuRustAdler(const char* s) { (void)s; return 0; }
EOF
for shape in hello brain lab safpad; do
  cc -shared -fPIC -Wl,--no-undefined -Itests/jni_stub -o "$shape_tmp/$shape.so" "$shape_tmp/$shape/native.c" "$shape_tmp/stubs.c" -lm -lpthread 2>"$shape_tmp/$shape.log" || { shape_ok=0; cat "$shape_tmp/$shape.log"; }
done
if [ $shape_ok -eq 1 ]; then
  echo "ok   0.30.2 shape matrix link (hello/brain/lab/safpad --no-undefined, enum vocab, saf/pad push)"
else
  echo "FAIL 0.30.2 shape matrix"; fail=1
fi
rm -rf "$shape_tmp"

[ $fail -eq 0 ] && echo "ALL EXAMPLE TESTS PASSED" || echo "SOME TESTS FAILED"
exit $fail
