// tests — compiler unit tests (module map in main.rs).
use crate::*;


fn codes(src: &str) -> Vec<&'static str> {
    match check_source(src) {
        Ok(_) => vec![],
        Err(diags) => diags.iter().map(|d| d.code).collect(),
    }
}

#[test]
fn hello_checks_clean() {
    assert!(check_source(include_str!("../examples/hello.laghu")).is_ok());
}
#[test]
fn weather_checks_clean_with_effects() {
    let prog = check_source(include_str!("../examples/weather.laghu")).expect("weather should check");
    assert!(prog.effects["refresh"].contains("io"));
    assert!(prog.effects["refresh"].contains("wakesRadio"));
    assert!(prog.effects["locate"].contains("gps"));
}
#[test]
fn draw_calling_io_is_jank_error() {
    assert!(codes(include_str!("../examples/bad-draw-io.laghu")).contains(&"E2001"));
}
#[test]
fn missing_label_and_small_target() {
    let c = codes(include_str!("../examples/bad-missing-label.laghu"));
    assert!(c.contains(&"E1001") && c.contains(&"E1002"));
}
#[test]
fn gps_without_capability() {
    assert!(codes(include_str!("../examples/bad-gps-no-cap.laghu")).contains(&"E1101"));
}
#[test]
fn nonserializable_state_rejected() {
    let c = codes(include_str!("../examples/bad-nonserializable-state.laghu"));
    assert_eq!(c.iter().filter(|x| **x == "E3001").count(), 2);
}
#[test]
fn nonexhaustive_when_rejected() {
    assert!(codes(include_str!("../examples/bad-when.laghu")).contains(&"E1201"));
}
#[test]
fn effect_inference_is_transitive() {
    let src = "state S { x: String = \"\" }\n\
                   fun inner(inout s: S) { s.x = httpGet(\"a\") }\n\
                   fun outer(inout s: S) { inner(s) }\n\
                   screen M(state: S) { column { text(state.x) } }";
    let prog = check_source(src).expect("should check");
    assert!(prog.effects["outer"].contains("io"));
}
#[test]
fn io_in_handler_is_legal() {
    let src = "state S { x: String = \"\" }\n\
                   fun load(inout s: S) { s.x = httpGet(\"a\") }\n\
                   screen M(state: S) { column { button(label = \"Load\") { load(state) } } }";
    assert!(check_source(src).is_ok());
}
#[test]
fn codegen_emits_jni_and_permissions() {
    let prog = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(c.contains("Java_app_laghu_proto_MainActivity_nativeEvent0"));
    assert!(c.contains("nativeSerialize"));
    assert!(kt.contains("external fun nativeGetTempF(): Long"));
    assert!(kt.contains("contentDescription = \"Toggle"));
    assert!(manifest.contains("ACCESS_COARSE_LOCATION"));
    assert!(manifest.contains("android.permission.INTERNET"));
}
#[test]
fn hello_manifest_has_no_permissions() {
    let prog = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(!manifest.contains("uses-permission"));
    // Play compliance: targetSdk 36, dynamic page-size helper, and
    // no Material styling without the declaration.
    assert!(manifest.contains("targetSdkVersion=\"36\""));
    assert!(c.contains("laghu_page_size_bytes"));
    assert!(c.contains("sysconf(_SC_PAGESIZE)"));
    assert!(!kt.contains("0xFF6750A4"));
    // Material preset: declaration styles the generated host only.
    let mat = check_source(include_str!("../examples/material.laghu")).unwrap();
    let (_mc, mkt, mmanifest) = generate(&mat).unwrap();
    assert!(mmanifest.contains("targetSdkVersion=\"36\""));
    for needle in ["0xFF6750A4", "0xFFFFFBFE", "0xFFEADDFF", "cornerRadius = dp(20)", "setStroke(dp(1)"] {
        assert!(mkt.contains(needle), "material host {}", needle);
    }
    assert!(codes(include_str!("../examples/bad-theme.laghu")).contains(&"E3903"));
    let dup = "theme = \"material\"\ntheme = \"material\"\nstate S { x: Int = 0 } screen M(state: S) { column { text(\"x\") } }";
    assert!(codes(dup).contains(&"E3903"));
}
#[test]
fn json_diagnostic_shape() {
    let d = Diag::new("E1001", "msg \"quoted\"", 3, 5, "fix it");
    let j = d.json("a.laghu");
    assert!(j.contains("\"code\":\"E1001\""));
    assert!(j.contains("\\\"quoted\\\""));
}
#[test]
fn malformed_input_never_panics() {
    // Deterministic fuzz-ish sweep over mutated example sources.
    let base = include_str!("../examples/weather.laghu");
    let bytes: Vec<char> = base.chars().collect();
    let mut seed: u64 = 0x12345678;
    let mut next = move || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1); (seed >> 33) as usize };
    for _ in 0..400 {
        let mut mutated = bytes.clone();
        for _ in 0..8 {
            let i = next() % mutated.len();
            mutated[i] = "{}()[]\"=<>!abcxyz0123 \n".chars().nth(next() % 22).unwrap_or('x');
        }
        let src: String = mutated.iter().collect();
        let _ = check_source(&src); // must return, never panic
    }
    for src in ["", "}", "state", "screen (", "\"unterminated", "fun f( {", "state S { x: }", "\u{1f600}\u{1f600}"] {
        let _ = check_source(src);
    }
}
#[test]
fn schema_fingerprint_distinguishes_apps_and_gates_restore() {
    // Device-found 2026-12-17: hello installed over weather (same
    // package) restored weather state positionally -> "Hello, 72".
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let wgen = Gen::new(&weather).unwrap();
    let hgen = Gen::new(&hello).unwrap();
    assert_eq!(schema_canonical(&hgen), "HelloState(count:Int,name:String)");
    assert_ne!(schema_fingerprint(&wgen), schema_fingerprint(&hgen));
    // Fingerprint is stable for the same schema (round-trip identity).
    let hello2 = check_source(include_str!("../examples/hello.laghu")).unwrap();
    assert_eq!(schema_fingerprint(&hgen), schema_fingerprint(&Gen::new(&hello2).unwrap()));
    // Generated C: serialize writes header + descriptor; restore
    // migrates by exact name+type, legacy foreign defaults.
    let (hc, hkt, _) = generate(&hello).unwrap();
    assert!(hc.contains(&format!("#define DYN_STATE_SCHEMA \"{}\"", schema_fingerprint(&hgen))));
    assert!(hc.contains("LAGHU_SCHEMA_DESCRIPTOR"));
    assert!(hc.contains("descriptor-migration"));
    assert!(hc.contains("legacy-foreign-defaults"));
    assert!(hc.contains("laghu_defaults(); return;"));
    // Host applies system-bar insets (edge-to-edge, targetSdk 36).
    assert!(hkt.contains("setOnApplyWindowInsetsListener"));
    assert!(hkt.contains("WindowInsets.Type.systemBars()"));
    assert!(hkt.contains("requestApplyInsets()"));
}
#[test]
fn schema_migration_descriptor_e1404_and_lab_verdicts() {
    // Phase 1.1: descriptor carries exact field name:type + screens;
    // record shapes embed so record changes are type changes.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let hgen = Gen::new(&hello).unwrap();
    assert_eq!(schema_descriptor(&hgen),
        "schema2\tf:count:Int\tf:name:String\ts:Hello");
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let wgen = Gen::new(&weather).unwrap();
    // Weather fingerprint unchanged; descriptor has no count/name,
    // so weather -> hello migrates nothing (never "Hello, 72").
    assert_eq!(schema_fingerprint(&wgen), "laghustate1:9aaeda4f4e286ca0");
    let wdesc = schema_descriptor(&wgen);
    assert!(wdesc.contains("f:tempF:Int"), "{}", wdesc);
    assert!(wdesc.contains("f:hourly:List<String>"), "{}", wdesc);
    assert!(!wdesc.contains("f:count:"), "{}", wdesc);
    assert!(!wdesc.contains("f:name:"), "{}", wdesc);
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let lgen = Gen::new(&lab).unwrap();
    let ldesc = schema_descriptor(&lgen);
    assert!(ldesc.contains("f:items:List<LabItem(id:Int;title:String;value:Int)>"), "{}", ldesc);
    assert!(ldesc.contains("f:rMigration:String"), "{}", ldesc);
    assert!(ldesc.contains("s:StateSection"), "{}", ldesc);
    // Generated Lab C: migration intrinsics + honest verdict labels,
    // schema-reset semantics updated, run-all/report wiring in source.
    let (c, kt, manifest) = generate(&lab).unwrap();
    for needle in ["laghu_builtin_labMigration(void)",
                   "laghu_builtin_labMigrationType(void)",
                   "laghu_builtin_labMigrationNav(void)",
                   "migration(simulated old->new)",
                   "migrationType(simulated)",
                   "migrationNav(simulated)",
                   "foreignHeaderWithDescriptor->preservedByNameType=",
                   "legacyForeignNoDescriptor->defaults=",
                   "descriptor-migration", "legacy-exact-positional"] {
        assert!(c.contains(needle), "lab native {}", needle);
    }
    assert!(kt.contains("state-via-descriptor-migration"));
    assert!(!kt.contains("fingerprint-mismatch-resets-all"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
    let src = include_str!("../examples/lab.laghu");
    for needle in ["state.rMigration = labMigration()",
                   "state.rMigrationType = labMigrationType()",
                   "state.rMigrationNav = labMigrationNav()",
                   "migration: ${state.rMigration}",
                   "migrationType: ${state.rMigrationType}",
                   "migrationNav: ${state.rMigrationNav}"] {
        assert!(src.contains(needle), "lab source {}", needle);
    }
    // E1404: migration intrinsics without probe fields are a
    // designed diagnostic with a fix entry, not a C failure.
    let no_probes = "state S { x: String = \"\" } screen M(state: S) { column { button(label = \"G\") { state.x = labMigration() } } }";
    assert!(codes(no_probes).contains(&"E1404"));
    assert!(ERROR_CODE_FIXES.iter().any(|(code, _)| *code == "E1404"));
    // Reload-sim mirrors the device rule now.
    let sim = hot_reload_sim(
        "state S { count: Int = 0, old: Int = 1 } screen H(state: S) { column { text(\"x\") } }",
        "state S { count: Int = 0, extra: Bool = false } screen H(state: S) { column { text(\"x\") } }")
        .unwrap();
    assert!(sim.contains("currentDeviceRule=descriptor-migration-by-name+type"), "{}", sim);
}
#[test]
fn live_weather_and_diagnostics_generated() {
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, wkt, wmanifest) = generate(&weather).unwrap();
    // Host bridge: intent queued natively, host fetches off UI thread.
    assert!(wc.contains("g_pending"));
    assert!(wc.contains("nativeWeatherResult"));
    assert!(wc.contains("nativeWeatherError"));
    assert!(wkt.contains("api.open-meteo.com"));
    assert!(wkt.contains("geocoding-api.open-meteo.com"));
    assert!(wkt.contains("requestPermissions"));
    assert!(wkt.contains("executor.execute"));
    assert!(wmanifest.contains("ACCESS_FINE_LOCATION"));
    assert!(wmanifest.contains("INTERNET"));
    assert!(wmanifest.contains("versionCode=\"58\""));
    // Diagnostics generated for weather AND hello; hello has no facade.
    assert!(wkt.contains("Run scenario"));
    assert!(wkt.contains("Simulate process death"));
    // 0.3.1 diagnostics fixes: persisted fetch counters, measured
    // crossing (no -1 placeholder), scenario awaits on its own thread.
    assert!(wkt.contains("diagFetchCount"));
    assert!(wkt.contains("loadDiagCounters()"));
    assert!(wkt.contains("timedCrossing"));
    assert!(wkt.contains("unmeasured"));
    assert!(wkt.contains("scenarioExecutor.execute"));
    assert!(wkt.contains("cachedKept="));
    assert!(wkt.contains("timed out after 20s"));
    assert!(wkt.contains("framesWithNoUiRefresh"));
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (_hc, hkt, hmanifest) = generate(&hello).unwrap();
    assert!(hkt.contains("Run scenario"));
    assert!(hkt.contains("jniCrossings"));
    assert!(!hkt.contains("open-meteo"));
    assert!(!hmanifest.contains("INTERNET"));
    assert!(!hmanifest.contains("ACCESS_FINE_LOCATION"));
    // Weather state carries loading/error/status as serializable values.
    let wgen = Gen::new(&weather).unwrap();
    assert!(schema_canonical(&wgen).contains("loading:Bool"));
    assert!(schema_canonical(&wgen).contains("error:String"));
    assert!(schema_canonical(&wgen).contains("latMicro:Int"));
}
#[test]
fn background_interval_floor_is_energy_error() {
    assert!(codes(include_str!("../examples/bad-background-interval.laghu")).contains(&"E2101"));
    // 15m exactly is legal; 3h in weather checks clean (above).
    let ok = "state S { x: String = \"\" }\n\
                   fun r(inout s: S) { s.x = httpGet(\"a\") }\n\
                   background refresh every 15m { r(state) }\n\
                   screen M(state: S) { column { text(state.x) } }";
    assert!(check_source(ok).is_ok());
}
#[test]
fn background_rejects_gps_draw_and_blocking() {
    let gps = "state S { x: String = \"\" }\n\
                   fun loc(inout s: S, cap location: Location) { currentLocation(location) }\n\
                   background refresh every 3h { loc(state) }\n\
                   screen M(state: S) { column { text(state.x) } }";
    assert!(codes(gps).contains(&"E2102"));
    let draw = "state S { x: String = \"\" }\n\
                    draw fun drawIt(inout s: S) { s.x = \"y\" }\n\
                    background refresh every 3h { drawIt(state) }\n\
                    screen M(state: S) { column { text(state.x) } }";
    assert!(codes(draw).contains(&"E2102"));
    let block = "state S { x: String = \"\" }\n\
                     fun nap(inout s: S) { sleep() }\n\
                     background refresh every 3h { nap(state) }\n\
                     screen M(state: S) { column { text(state.x) } }";
    assert!(codes(block).contains(&"E2102"));
}
#[test]
fn widget_and_background_generated_hello_excluded() {
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, wkt, wmanifest) = generate(&weather).unwrap();
    // Language surface -> generated host.
    assert!(wc.contains("nativeBackgroundRefresh"));
    assert!(wc.contains("Java_app_laghu_proto_LaghuBridge_nativeBackgroundRefresh"));
    assert!(wkt.contains("class LaghuWidgetProvider : AppWidgetProvider()"));
    assert!(wkt.contains("class LaghuRefreshJob : JobService()"));
    assert!(wkt.contains("setPeriodic(BG_INTERVAL_MS"));
    assert!(wkt.contains("const val BG_INTERVAL_MS = 10800000L"));
    assert!(wkt.contains("NETWORK_TYPE_ANY"));
    assert!(wkt.contains("setPersisted(true)"));
    assert!(wkt.contains("Run background job now (test)"));
    assert!(wkt.contains("backgroundRefresh"));
    assert!(wkt.contains("widgetLines()"));
    assert!(wmanifest.contains("RECEIVE_BOOT_COMPLETED"));
    // 0.4.1 launch-crash regression: connectivity constraint needs
    // ACCESS_NETWORK_STATE; scheduling is guarded, never crashes.
    assert!(wmanifest.contains("ACCESS_NETWORK_STATE"));
    assert!(wkt.contains("catch (e: SecurityException)"));
    assert!(wkt.contains("diagScheduleError"));
    assert!(wkt.contains("scheduleError="));
    assert!(wmanifest.contains("android.permission.BIND_JOB_SERVICE"));
    assert!(wmanifest.contains("android.appwidget.action.APPWIDGET_UPDATE"));
    assert!(wmanifest.contains("LaghuWidgetProvider"));
    assert!(wmanifest.contains("LaghuRefreshJob"));
    assert!(wmanifest.contains("@xml/laghu_widget_info"));
    // 0.4.2 widget fixes: provider renders persisted state on
    // placement (onEnabled/onUpdate, no activity), exactly one
    // generated updated line (state.status is not a widget line),
    // styled per-line layout on a rounded background.
    assert!(wkt.contains("override fun onEnabled"));
    assert!(wkt.contains("widgetLinesFromPersistedState"));
    assert!(wkt.contains("const val WIDGET_LINE_COUNT = 3"));
    assert!(!wkt.contains("nativeGetStatus().toString()"));
    let res = gen_resources(&weather);
    assert_eq!(res.len(), 4);
    assert!(res.iter().any(|(p, c)| p == "res/layout/laghu_widget.xml"
        && c.contains("widget_line_0") && c.contains("widget_line_1")
        && c.contains("widget_line_2") && !c.contains("widget_line_3")
        && c.contains("@drawable/laghu_widget_bg")
        && c.contains("android:padding=\"16dp\"")
        && c.contains("34sp")));
    assert!(res.iter().any(|(p, c)| p == "res/drawable/laghu_widget_bg.xml"
        && c.contains("<corners") && c.contains("<solid")));
    assert!(res.iter().any(|(p, c)| p == "res/xml/laghu_widget_info.xml"
        && c.contains("updatePeriodMillis=\"0\"")
        && c.contains("targetCellWidth=\"3\"")
        && c.contains("resizeMode=\"horizontal|vertical\"")));
    // Hello declares neither: no receiver/job/widget/permissions at all.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (hc, hkt, hmanifest) = generate(&hello).unwrap();
    // 0.17.1: bridge JNI wrappers always emitted (host declares
    // LaghuBridge externals in every app); widget/background
    // surface itself still excluded from hello.
    assert!(hc.contains("Java_app_laghu_proto_LaghuBridge_nativeSerialize("));
    assert!(!hc.contains("nativeBackgroundRefresh"));
    assert!(!hkt.contains("AppWidgetProvider"));
    assert!(!hkt.contains("JobScheduler"));
    assert!(!hkt.contains("LaghuRefreshJob"));
    assert!(!hmanifest.contains("RECEIVE_BOOT_COMPLETED"));
    assert!(!hmanifest.contains("ACCESS_NETWORK_STATE"));
    assert!(!hmanifest.contains("receiver"));
    assert!(!hmanifest.contains("uses-permission"));
    assert!(gen_resources(&hello).is_empty());
}
#[test]
fn widget_rejects_interactive_ui_and_io() {
    let btn = "state S { x: String = \"\" }\n\
                   widget W { button(label = \"Go\") { } }\n\
                   screen M(state: S) { column { text(state.x) } }";
    assert!(codes(btn).contains(&"E2103"));
    let io = "state S { x: String = \"\" }\n\
                  fun load(inout s: S) -> String { return httpGet(\"a\") }\n\
                  widget W { text(load(state)) }\n\
                  screen M(state: S) { column { text(state.x) } }";
    assert!(codes(io).contains(&"E2001"));
}
#[test]
fn weather_facade_requires_state_fields() {
    let src = "state S { location: String = \"x\" }\n\
                   fun r(inout s: S) { fetchWeather(s.location) }\n\
                   screen W(state: S) { column { text(state.location) } }";
    assert!(codes(src).contains(&"E1401"));
}
#[test]
fn parse_error_is_diagnostic_not_panic() {
    assert_eq!(codes("state {"), vec!["E0001"]);
}

#[test]
fn lab_checks_clean_and_generates_multiscreen() {
    let prog = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab should check");
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(manifest.contains("Laghu Lab"));
    // 0.8.0: notification declaration + pingNetwork generate exactly
    // POST_NOTIFICATIONS + INTERNET; no location/background perms.
    assert!(manifest.contains("POST_NOTIFICATIONS"), "lab manifest: {}", manifest);
    assert!(manifest.contains("android.permission.INTERNET"));
    assert!(!manifest.contains("ACCESS_FINE_LOCATION"));
    assert!(!manifest.contains("RECEIVE_BOOT_COMPLETED"));
    assert!(c.contains("LAGHU_SCREEN_COUNT 10"));
    assert!(c.contains("nav:"));
    assert!(kt.contains("when (nativeCurrentScreen())"));
    assert!(kt.contains("runLabTest"));
    assert!(kt.contains("OnBackInvokedDispatcher"));
}
#[test]
fn navigation_errors_are_designed() {
    assert!(codes(include_str!("../examples/bad-navigate-unknown.laghu")).contains(&"E1501"));
    assert!(codes(include_str!("../examples/bad-navigate-draw.laghu")).contains(&"E1502"));
    assert!(codes(include_str!("../examples/bad-duplicate-screen.laghu")).contains(&"E1503"));
    let mixed = "state A { x: Int = 0 } state B { y: Int = 0 } screen H(state: A) { column { text(\"a\") } } screen O(state: B) { column { text(\"b\") } }";
    assert!(codes(mixed).contains(&"E1504"));
    let no_lab_result = "state A { x: Int = 0 } screen H(state: A) { column { button(label = \"T\") { hostTest(\"idle\") } } }";
    assert!(codes(no_lab_result).contains(&"E1402"));
}
#[test]
fn collections_language_surface_and_errors() {
    // Append/index/count/record-field mutation check clean.
    let ok = "record Item { id: Int = 0, title: String = \"\", value: Int = 0 }\n\
                  state S { items: List<Item> = [], names: List<String> = [], scores: List<Int> = [] }\n\
                  fun demo(inout state: S) { state.items.append(Item(id = 1, title = \"a\", value = 2)); state.names.append(\"x\"); state.scores.append(3); state.items[0].value = state.items.count + state.scores[0] }\n\
                  screen M(state: S) { column { text(\"${state.items.count}\") list(state.items) { text(item) } button(label = \"Go\") { demo(state) } } }";
    assert!(check_source(ok).is_ok(), "{:?}", codes(ok));
    assert!(codes(include_str!("../examples/bad-collection-shape.laghu")).contains(&"E3101"));
    assert!(codes(include_str!("../examples/bad-collection-misuse.laghu")).contains(&"E3102"));
    assert!(codes(include_str!("../examples/bad-record-field.laghu")).contains(&"E3103"));
    let no_items = "state S { x: String = \"\" } screen M(state: S) { column { button(label = \"G\") { state.x = labStateGate() } } }";
    assert!(codes(no_items).contains(&"E1403"));
}
#[test]
fn collections_ops_filter_map_sort_rows_and_lab_verdicts() {
    // Phase 1.2 surface: remove/insert/sort/sortBy/filter/map on
    // record/int/string lists, named pure functions, multi-field
    // rows with an image placeholder slot.
    let ok = "record Item { id: Int = 0, title: String = \"\", value: Int = 0 }\n\
                  state S { items: List<Item> = [], names: List<String> = [], scores: List<Int> = [] }\n\
                  fun keepBig(item: Item) -> Bool { return item.value >= 20 }\n\
                  fun bump(item: Item) -> Item { return Item(id = item.id, title = item.title, value = item.value + 100) }\n\
                  fun keepScore(s: Int) -> Bool { return s >= 20 }\n\
                  fun dbl(s: Int) -> Int { return s * 2 }\n\
                  fun keepName(n: String) -> Bool { return n != \"drop\" }\n\
                  fun shout(n: String) -> String { return \"${n}!\" }\n\
                  fun demo(inout state: S) { state.items.insert(0, Item(id = 1, title = \"a\", value = 30)); state.items.remove(0); state.items.sortBy(value); state.items.sortBy(title); state.items.filter(keepBig); state.items.map(bump); state.scores.sort(); state.scores.filter(keepScore); state.scores.map(dbl); state.names.sort(); state.names.filter(keepName); state.names.map(shout) }\n\
                  screen M(state: S) { column { list(state.items) { row { imagePlaceholder(label = \"Item image\") text(item.title) text(\"${item.value}\") } } button(label = \"Go\") { demo(state) } } }";
    let prog = check_source(ok).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| x.code).collect::<Vec<_>>()));
    let (c, kt, _) = generate(&prog).unwrap();
    for needle in ["LaghuPVItem_remove", "LaghuPVItem_insert", "laghu_cmp_item_value",
                   "laghu_cmp_item_title", "LaghuPVItem_filter(&state->items, laghu_keepBig)",
                   "LaghuPVItem_map(&state->items, laghu_bump)",
                   "LaghuPVInt_sort_cmp(&state->scores, laghu_cmp_int)",
                   "LaghuPVStr_filter(&state->names, laghu_keepName)",
                   "g_pv_oob_noops", "[image: Item image]", "laghu_it->title"] {
        assert!(c.contains(needle), "generated C missing {}", needle);
    }
    assert!(kt.contains("split(\"\\u001F\")"), "adapter binds row parts");
    // Designed errors E3104-E3107, each with a gallery fix entry.
    assert!(codes(include_str!("../examples/bad-collection-arg.laghu")).contains(&"E3104"));
    assert!(codes(include_str!("../examples/bad-collection-filter.laghu")).contains(&"E3105"));
    assert!(codes(include_str!("../examples/bad-collection-sort.laghu")).contains(&"E3106"));
    assert!(codes(include_str!("../examples/bad-row-template.laghu")).contains(&"E3107"));
    for code in ["E3104", "E3105", "E3106", "E3107"] {
        assert!(ERROR_CODE_FIXES.iter().any(|(c, _)| *c == code), "fix entry {}", code);
    }
    assert_eq!(ERROR_CODE_FIXES.len(), 101);
    // Misuse shapes: sort() on records, sortBy on scalars, impure
    // filter function, mutation in draw.
    let sort_rec = "record Item { id: Int = 0, title: String = \"\", value: Int = 0 } state S { items: List<Item> = [] } screen M(state: S) { column { button(label = \"G\") { state.items.sort() } } }";
    assert!(codes(sort_rec).contains(&"E3106"));
    let sortby_scalar = "state S { scores: List<Int> = [] } screen M(state: S) { column { button(label = \"G\") { state.scores.sortBy(value) } } }";
    assert!(codes(sortby_scalar).contains(&"E3106"));
    let impure = "state S { scores: List<Int> = [] } fun keepIo(s: Int) -> Bool { pingNetwork(); return s >= 20 } screen M(state: S) { column { button(label = \"G\") { state.scores.filter(keepIo) } } }";
    assert!(codes(impure).contains(&"E3105"), "{:?}", codes(impure));
    let draw_mut = "state S { scores: List<Int> = [] } screen M(state: S) { column { text(\"${state.scores.count}\") list(state.scores) { text(item) } } }";
    assert!(check_source(draw_mut).is_ok());
    // Lab verdicts: dedicated fields, State buttons, run-all,
    // report lines, native verdict bodies, multi-field rows.
    let lab_src = include_str!("../examples/lab.laghu");
    for needle in ["rCollections: String = \"not run yet\"",
                   "rCollectionsSharing: String = \"not run yet\"",
                   "state.rCollections = labCollections()",
                   "state.rCollectionsSharing = labCollectionsSharing()",
                   "collections: ${state.rCollections}",
                   "collectionsSharing: ${state.rCollectionsSharing}",
                   "fun labCollectionsDemo", "state.items.sortBy(value)",
                   "state.items.filter(keepBigItem)", "state.items.map(bumpItem)",
                   "imagePlaceholder(label = \"Item image\")", "text(item.title)"] {
        assert!(lab_src.contains(needle), "lab.laghu missing {}", needle);
    }
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (lc, lkt, _) = generate(&lab).unwrap();
    for needle in ["laghu_builtin_labCollections(void)",
                   "laghu_builtin_labCollectionsSharing(void)",
                   "ops=remove/insert/sortBy(value)/filter(value>=5000)/map(value+100)",
                   "sharedTrieNodes=", "oobNoops=", "[image: Item image]"] {
        assert!(lc.contains(needle), "lab native.c missing {}", needle);
    }
    assert!(lkt.contains("nativeSetRCollections"));
    // Weather hourly single-part row + fingerprint unchanged.
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, _, _) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"));
    assert!(wc.contains("nativeGetHourlyRow"));
}
#[test]
fn lab_state_section_generates_persistent_vector() {
    let prog = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(c.contains("SoA stored layout: LaghuPVLabItem"));
    assert!(c.contains("laghu_builtin_labStateGate"));
    assert!(c.contains("checksum == 399537"));
    assert!(c.contains("sharedNodes="));
    assert!(c.contains("nativeGetItemsCount"));
    assert!(kt.contains("external fun nativeGetItemsCount(): Int"));
    // 0.7.0: virtualized list, no 50-row cap.
    assert!(!kt.contains("rendering capped at 50"));
    assert!(kt.contains("LaghuListAdapter"));
    assert!(kt.contains("nativeGetItemsRow"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("POST_NOTIFICATIONS"));
    // Weather hourly is a persistent vector now, no 16-item cap,
    // and its wire format/fingerprint are unchanged (below).
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, _, _) = generate(&weather).unwrap();
    assert!(wc.contains("LAGHU_PV_DEFINE(LaghuPVStr"));
    assert!(!wc.contains("hourly_count"));
    assert!(!wc.contains("[16][64]"));
}
#[test]
fn single_screen_fingerprint_unchanged_by_multiscreen() {
    // Weather 0.4.2 fingerprint must survive so saved state carries over.
    let prog = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (c, _, _) = generate(&prog).unwrap();
    assert!(c.contains("laghustate1:9aaeda4f4e286ca0"));
}
#[test]
fn rendering_retained_damage_virtualized_generated() {
    // Canvas draw commands check clean; IO in canvas is E2001;
    // interactive UI inside canvas is E1304.
    assert!(codes(include_str!("../examples/bad-canvas-io.laghu")).contains(&"E2001"));
    let bad_child = "state S { x: Int = 0 } screen M(state: S) { column { canvas(label = \"c\") { button(label = \"B\") { state.x = 1 } } } }";
    assert!(codes(bad_child).contains(&"E1304"));
    let ok_canvas = "state S { x: Int = 0 } screen M(state: S) { column { canvas(label = \"c\", height = 180) { rect(x = 0, y = 0, w = 360, h = 220, color = \"navy\", color2 = \"teal\", gradient = true) circle(cx = state.x, cy = 60, r = 18, color = \"amber\") drawText(text = \"t ${state.x}\", x = 16, y = 28, size = 16, color = \"white\") } } }";
    assert!(check_source(ok_canvas).is_ok(), "{:?}", codes(ok_canvas));
    // Lab: retained diff + damage + virtualized list + host tests.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (c, kt, manifest) = generate(&lab).unwrap();
    assert!(c.contains("laghu_canvas_commands"));
    assert!(c.contains("nativeCanvasCommands"));
    assert!(kt.contains("class LaghuCanvasView"));
    assert!(kt.contains("invalidate(dirty)"));
    assert!(kt.contains("class LaghuListAdapter"));
    assert!(kt.contains("ListView(this)"));
    assert!(kt.contains("updaters.add"));
    assert!(kt.contains("viewUpdates"));
    assert!(kt.contains("runFrameTest"));
    assert!(kt.contains("runDamageTest"));
    assert!(kt.contains("runIdle5Test"));
    assert!(kt.contains("runListTest"));
    assert!(kt.contains("runTextTest"));
    // 0.7.1 idle window: baseline after settle, bookkeeping
    // excluded and reported, verdict write outside the window.
    assert!(kt.contains("bookkeepingRefreshes="));
    assert!(kt.contains("bookkeepingDraws="));
    assert!(kt.contains("verdictWriteExcluded=true"));
    assert!(kt.contains("settleMs="));
    assert!(kt.contains("anchor.postDelayed"));
    // 0.7.1 list self-populate: native setup generated for Lab,
    // verdict reports setupMs; no unreachable PARTIAL instruction.
    assert!(c.contains("laghu_builtin_labEnsureItems"));
    assert!(c.contains("nativeLabEnsureItems"));
    assert!(kt.contains("external fun nativeLabEnsureItems(): String"));
    assert!(kt.contains("selfPopulated="));
    assert!(kt.contains("setupMs="));
    assert!(!kt.contains("populate 10000 first"));
    assert!(!kt.contains("PARTIAL list"));
    // Text test a11y walk is null/exception-guarded.
    assert!(kt.contains("AccessibilityNodeInfo?"));
    assert!(kt.contains("LaghuGPU-GLES"));
    assert!(!kt.contains("RadarView"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("POST_NOTIFICATIONS"));
    // Weather: radar display list + virtualized hourly, fingerprint
    // and permissions unchanged.
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, wkt, wmanifest) = generate(&weather).unwrap();
    assert!(wc.contains("laghu_canvas_commands"));
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"));
    assert!(wkt.contains("Radar preview"));
    assert!(wkt.contains("nativeGetHourlyRow"));
    assert!(wmanifest.contains("ACCESS_NETWORK_STATE"));
    // Hello: no canvas/list surface at all.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (hc, hkt, hmanifest) = generate(&hello).unwrap();
    assert!(!hc.contains("laghu_canvas_commands"));
    assert!(!hkt.contains("LaghuCanvasView"));
    assert!(!hkt.contains("LaghuListAdapter"));
    assert!(!hkt.contains("nativeCanvasCommands"));
    assert!(!hkt.contains("external fun nativeLabEnsureItems"));
    assert!(!hmanifest.contains("uses-permission"));
}
#[test]
fn effects_energy_budget_notification_generated() {
    // Designed errors E2201-E2204.
    assert!(codes(include_str!("../examples/bad-budget-wakeups.laghu")).contains(&"E2201"));
    assert!(codes(include_str!("../examples/bad-polling-no-optin.laghu")).contains(&"E2202"));
    assert!(codes(include_str!("../examples/bad-wakelock-no-decl.laghu")).contains(&"E2203"));
    assert!(codes(include_str!("../examples/bad-notify-no-decl.laghu")).contains(&"E2204"));
    // Opt-ins/declarations that satisfy the contracts check clean.
    let polling_ok = "state S { x: String = \"\" }\n\
            @polling(reason = \"lab probe\")\n\
            fun pollLoop(inout state: S) { startPolling() }\n\
            screen M(state: S) { column { button(label = \"P\") { pollLoop(state) } } }";
    assert!(check_source(polling_ok).is_ok(), "{:?}", codes(polling_ok));
    let wakelock_ok = "state S { x: String = \"\" }\n\
            wakeLock { justification = \"media playback\", timeout = 10m }\n\
            fun keep(inout state: S) { holdWakeLock() }\n\
            screen M(state: S) { column { button(label = \"K\") { keep(state) } } }";
    let wl = check_source(wakelock_ok).expect("declared wake lock checks");
    let (_, wlkt, wlmanifest) = generate(&wl).unwrap();
    assert!(wlmanifest.contains("WAKE_LOCK"));
    assert!(wlkt.contains("PARTIAL_WAKE_LOCK"));
    assert!(wlkt.contains("wakeLockTimeoutMinutes * 60_000L"));
    let wakelock_no_timeout = "state S { x: String = \"\" }\n\
            wakeLock { justification = \"media playback\" }\n\
            fun keep(inout state: S) { holdWakeLock() }\n\
            screen M(state: S) { column { button(label = \"K\") { keep(state) } } }";
    assert!(codes(wakelock_no_timeout).contains(&"E2203"));
    // Budget floor disagreement is E2201 even within wakeup cap.
    let floor_bad = "state S { location: String = \"x\", latMicro: Int = 0, lonMicro: Int = 0, tempF: Int = 0, condition: String = \"\", hourly: List<String> = [], loading: Bool = false, error: String = \"\", status: String = \"\" }\n\
            budget { wakeupsPerDay = 24, backgroundIntervalMin = 3h }\n\
            fun r(inout state: S) { fetchWeather(state.location) }\n\
            background refresh every 60m { r(state) }\n\
            screen W(state: S) { column { text(state.location) } }";
    assert!(codes(floor_bad).contains(&"E2201"));
    // Effect table rows: draw pure, handler io/notifies, background.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let table = effect_table_text(&lab);
    assert!(table.contains("screen.draw EffectsSection []"), "{}", table);
    assert!(table.contains("screen.handler EffectsSection [io, notifies, wakesRadio]"), "{}", table);
    assert!(table.contains("fun labNotifyDemo [notifies]"));
    assert!(table.contains("fun labBatchDemo [io, wakesRadio]"));
    assert!(table.contains("notification alerts channel=alerts [notifies]"));
    assert!(effect_table_json(&lab).contains("\"kind\":\"screen.draw\""));
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let wtable = effect_table_text(&weather);
    assert!(wtable.contains("background refresh every 180m [background, io, wakesRadio]"), "{}", wtable);
    assert!(wtable.contains("widget Weather []"));
    // Lab generation: channel, permission at use, tap intent,
    // coalescing counters, verdict functions, queue.
    let (c, kt, manifest) = generate(&lab).unwrap();
    assert!(c.contains("laghu_builtin_labEffectTable"));
    assert!(c.contains("laghu_queue_request"));
    assert!(c.contains("nativeLabEffectTable"));
    assert!(kt.contains("NotificationChannel"));
    assert!(kt.contains("POST_NOTIFICATIONS"));
    assert!(kt.contains("requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 42)"));
    assert!(kt.contains("setContentIntent(tap)"));
    assert!(kt.contains("fetchesCoalesced"));
    assert!(kt.contains("coalesceWindowMs=250"));
    assert!(kt.contains("effectsVerdict()"));
    assert!(kt.contains("wakeupsVerdict()"));
    assert!(kt.contains("energyVerdict()"));
    assert!(kt.contains("point-in-time read, not a drain claim"));
    assert!(manifest.contains("POST_NOTIFICATIONS"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
    // Weather: no notification surface, fingerprint/permissions hold.
    let (wc, wkt, wmanifest) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"));
    assert!(!wmanifest.contains("POST_NOTIFICATIONS"));
    assert!(!wkt.contains("NotificationChannel"));
    assert!(wkt.contains("fetchInFlight")); // fetch coalescing
    // Hello: none of the slice at all.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (hc, hkt, hmanifest) = generate(&hello).unwrap();
    assert!(!hmanifest.contains("uses-permission"));
    assert!(!hkt.contains("NotificationManager"));
    assert!(!hkt.contains("NotificationChannel"));
    assert!(!hkt.contains("open-meteo"));
    assert!(!hkt.contains("PARTIAL_WAKE_LOCK"));
    assert!(!hc.contains("nativeLabEffectTable"));
}
#[test]
fn lab_verdict_fields_are_distinct_per_test() {
    // 0.8.1 regression: the maintainer's 0.8.0 Background/budget line was
    // bound to the generic labResult, which every host test
    // overwrote, so it echoed the most recent verdict. Each test
    // now has a dedicated r* field, no verdict line binds
    // labResult, and delivery writes only the dedicated field.
    let src = include_str!("../examples/lab.laghu");
    assert!(!src.contains("${state.labResult}"), "no verdict line may bind the generic labResult");
    for field in ["rRoundTrip", "rDeath", "rSchema", "rDecl", "rStateRt",
                  "rGate", "rSharing", "rReplay", "rSchemaReset", "rFrame",
                  "rDamage", "rIdle", "rList", "rText", "rEffects",
                  "rNotify", "rBatch", "rWakeups", "rEnergy",
                  "rBackground", "rBridge", "rHost", "rConfig",
                  "rShareOut", "rShareIn", "rDeepLink", "rSafPick",
                  "rSafCreate", "rPermissions", "rLifecycle",
                  "rParallel", "rCancel", "rTaskLifecycle", "rTimeout",
                  "rChannel", "rTaskUi", "rArena", "rHandle",
                  "rLayout", "rAlloc", "rLeak", "rSoa", "rFfi",
                  "rJniBatch", "rToolchain", "rGallery", "rHotReload",
                  "rContext", "rDrainIdle", "rDrainAnim", "rDrainFetch",
                  "rMigration", "rMigrationType", "rMigrationNav",
                  "rCollections", "rCollectionsSharing"] {
        assert!(src.contains(&format!("{}: String = \"not run yet\"", field)),
                "dedicated verdict field {} with not-run default", field);
    }
    assert!(src.contains("Background/budget: ${state.rBackground}"));
    assert!(src.contains("Bridge: ${state.rBridge}"));
    assert!(src.contains("Host: ${state.rHost}"));
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (c, kt, manifest) = generate(&lab).unwrap();
    // One distinct setter per host test name in the delivery map.
    for (name, setter) in [("frame", "nativeSetRFrame"), ("damage", "nativeSetRDamage"),
                           ("idle5", "nativeSetRIdle"), ("list", "nativeSetRList"),
                           ("text", "nativeSetRText"), ("effects", "nativeSetREffects"),
                           ("notify", "nativeSetRNotify"), ("batch", "nativeSetRBatch"),
                           ("wakeups", "nativeSetRWakeups"), ("energy", "nativeSetREnergy"),
                           ("background", "nativeSetRBackground"), ("bridge", "nativeSetRBridge"),
                           ("config", "nativeSetRConfig"), ("shareOut", "nativeSetRShareOut"),
                           ("shareIn", "nativeSetRShareIn"), ("deepLink", "nativeSetRDeepLink"),
                           ("safPick", "nativeSetRSafPick"), ("safCreate", "nativeSetRSafCreate"),
                           ("permissions", "nativeSetRPermissions"),
                           ("lifecycle", "nativeSetRLifecycle"),
                           ("taskUi", "nativeSetRTaskUi"),
                           ("taskLifecycle", "nativeSetRTaskLifecycle"),
                           ("toolchain", "nativeSetRToolchain"),
                           ("gallery", "nativeSetRGallery"),
                           ("hotReload", "nativeSetRHotReload"),
                           ("context", "nativeSetRContext"),
                           ("drainIdle", "nativeSetRDrainIdle"),
                           ("drainAnim", "nativeSetRDrainAnim"),
                           ("drainFetch", "nativeSetRDrainFetch"),
                           ("all", "nativeSetRHost")] {
        let line = format!("\"{}\" -> \"{}\"", name, setter);
        assert_eq!(kt.matches(&line).count(), 1, "delivery map entry {}", line);
        assert!(c.contains(setter), "generated native setter {}", setter);
    }
    // Dedicated delivery must not also write the generic field:
    // nativeSetLabResult appears only in the fallback branch.
    assert_eq!(kt.matches("getMethod(\"nativeSetLabResult\"").count(), 1);
    assert!(kt.contains("only the\n            // fallback") || kt.contains("fallback for a host test"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
}


#[test]
fn drain_scenarios_generated_lab_only() {
    // 0.28.4: 600s idle/animation/fetch drain scenarios
    // in Effects, dedicated verdict fields, plugged = PARTIAL,
    // PASS only unplugged + completed + deltas, run-all excludes
    // drain, weather/hello carry no drain code or fields.
    let lab_src = include_str!("../examples/lab.laghu");
    for needle in ["hostTest(\"drainIdle\")", "hostTest(\"drainAnim\")",
                   "hostTest(\"drainFetch\")", "hostTest(\"drainCancel\")",
                   "Run-all EXCLUDES the three 10min drain scenarios",
                   "drainIdle: ${state.rDrainIdle}",
                   "drainAnim: ${state.rDrainAnim}",
                   "drainFetch: ${state.rDrainFetch}",
                   "Drain animation test canvas"] {
        assert!(lab_src.contains(needle), "lab source {}", needle);
    }
    // Report text (display/copy/save share it) carries drain lines.
    assert!(lab_src.contains("drainIdle: ${state.rDrainIdle}\\ndrainAnim:"));
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (c, kt, manifest) = generate(&lab).unwrap();
    for needle in ["runDrainTest(\"drainIdle\")", "runDrainTest(\"drainAnim\")",
                   "runDrainTest(\"drainFetch\")", "cancelDrainScenario()",
                   "BATTERY_PROPERTY_CHARGE_COUNTER",
                   "BATTERY_PROPERTY_CURRENT_NOW",
                   "chargeCounterDeltaUah=", "batteryPctDelta=",
                   "thermalStatusStart=", "screenOnStart=",
                   "brightnessStart=", "pluggedSamples=",
                   "WARNING pluggedIn drainMeaningless verdictWillBePARTIAL",
                   "pluggedIn(drain meaningless while charging; unplug and rerun)",
                   "deliberatePeriodicFetchEvery5s notCoalesced=true pingNetworkNotUsed=true",
                   "workload=animTickCanvasEveryVsync",
                   "workload=idleScreenOn progressBookkeepingOnly=true",
                   "RUNNING drain scenario=",
                   "drain600s excluded from run-all",
                   "600s differentiation run",
                   "0 delta = gauge resolution",
                   "unpluggedCompleted600sDeltasRecorded"] {
        assert!(kt.contains(needle), "lab host {}", needle);
    }
    // Plugged-PARTIAL logic: the label function checks plugged
    // (and cancel/screen-off/canvas) before completed/deltas,
    // so a plugged run can never reach PASS.
    let label_fn = kt.split("private fun drainVerdictLabel").nth(1).unwrap();
    let plugged_at = label_fn.find("pluggedAny -> \"PARTIAL\"").unwrap();
    let pass_at = label_fn.find("else -> \"PASS\"").unwrap();
    assert!(plugged_at < pass_at, "plugged PARTIAL precedes PASS");
    assert!(label_fn.contains("cancelled -> \"PARTIAL\""));
    assert!(label_fn.contains("!completed -> \"FAIL\""));
    assert!(label_fn.contains("!deltasRecorded -> \"FAIL\""));
    // Run-all must not start a drain scenario: the drain names
    // appear in dispatch/delivery only, never in the all branch.
    let all_branch = kt.split("\"all\" -> {").nth(1).unwrap()
        .split("else -> \"FAIL unknown host test").next().unwrap();
    assert!(!all_branch.contains("runDrainTest"), "run-all excludes drain");
    assert!(all_branch.contains("drain600s excluded from run-all"));
    for setter in ["nativeSetRDrainIdle", "nativeSetRDrainAnim",
                   "nativeSetRDrainFetch"] {
        assert!(c.contains(setter), "native setter {}", setter);
    }
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
    assert!(manifest.contains("INTERNET"));
    // Weather/hello: no drain code, fields, or strings; weather
    // fingerprint and hello permission-free state held.
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, wkt, wm) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"), "weather fingerprint held");
    for needle in ["runDrainTest", "drainVerdictLabel", "RDrainIdle",
                   "chargeCounterDeltaUah", "drain600s", "laghu-drain"] {
        assert!(!wkt.contains(needle) && !wc.contains(needle),
                "weather carries no {}", needle);
    }
    assert!(wm.contains("versionCode=\"58\""));
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (hc, hkt, hm) = generate(&hello).unwrap();
    for needle in ["runDrainTest", "drainVerdictLabel", "RDrainIdle",
                   "chargeCounterDeltaUah", "drain600s", "laghu-drain"] {
        assert!(!hkt.contains(needle) && !hc.contains(needle),
                "hello carries no {}", needle);
    }
    assert!(!hm.contains("uses-permission"));
    assert!(hm.contains("versionName=\"0.31.0\""));
}

#[test]
fn android_correctness_share_deeplink_saf_generated() {
    // 0.9.0 pillar 1: shareTarget/deepLink declarations, share/SAF
    // intrinsics, E1601-E1604, manifest filters only where declared.
    let no_field = "state A { x: Int = 0 } shareTarget { mime = \"text/plain\" } screen H(state: A) { column { text(\"hi\") } }";
    assert!(codes(no_field).contains(&"E1601"));
    let wrong_field = "state A { x: Int = 0 } shareTarget { mime = \"text/plain\", field = \"sharedText\" } screen H(state: A) { column { text(\"hi\") } }";
    assert!(codes(wrong_field).contains(&"E1601"));
    let bad_mime = "state A { sharedText: String = \"\" } shareTarget { mime = \"image/png\", field = \"sharedText\" } screen H(state: A) { column { text(\"hi\") } }";
    assert!(codes(bad_mime).contains(&"E1602"));
    let bad_link = "state A { x: Int = 0 } deepLink \"lab android\" -> H screen H(state: A) { column { text(\"hi\") } }";
    assert!(codes(bad_link).contains(&"E1603"));
    let unknown_screen = "state A { x: Int = 0 } deepLink \"laghu://lab/x\" -> Nope screen H(state: A) { column { text(\"hi\") } }";
    assert!(codes(unknown_screen).contains(&"E1501"));
    let pick_draw = "state A { x: Int = 0 } screen H(state: A) { column { text(pickFile(\"text/plain\")) } }";
    assert!(codes(pick_draw).contains(&"E1604"));
    let create_bg = "state A { x: Int = 0 } background refresh every 3h { createFile(\"a.txt\", \"text/plain\", \"hi\") } screen H(state: A) { column { text(\"hi\") } }";
    assert!(codes(create_bg).contains(&"E1604"));
    let share_bg_fn = "state A { x: Int = 0 } fun go(inout state: A) { shareText(\"x\") } background refresh every 3h { go(state) } screen H(state: A) { column { text(\"hi\") } }";
    assert!(codes(share_bg_fn).contains(&"E1604"), "transitive foreground-only");
    // Handler use is legal and carries io.
    let ok_src = "state A { sharedText: String = \"\", labResult: String = \"\" } shareTarget { mime = \"text/plain\", field = \"sharedText\" } deepLink \"laghu://lab/android\" -> H screen H(state: A) { column { button(label = \"Share\") { shareText(\"hi\") } button(label = \"Pick\") { pickFile(\"text/plain\") } } }";
    let prog = check_source(ok_src).unwrap();
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(manifest.contains("android.intent.action.SEND"));
    assert!(manifest.contains("android.intent.action.VIEW"));
    assert!(manifest.contains("android.intent.category.BROWSABLE"));
    assert!(manifest.contains("android:scheme=\"laghu\""));
    assert!(manifest.contains("android:host=\"lab\""));
    assert!(manifest.contains("android:pathPrefix=\"/android\""));
    assert!(manifest.contains("android:launchMode=\"singleTop\""));
    // SAF/share io must not drag INTERNET in.
    assert!(!manifest.contains("INTERNET"), "share/SAF-only app: {}", manifest);
    assert!(c.contains("laghu_builtin_shareText"));
    assert!(c.contains("laghu_builtin_pickFile"));
    assert!(kt.contains("ACTION_OPEN_DOCUMENT"));
    assert!(kt.contains("handleIncomingIntent"));
    assert!(kt.contains("persistedBeforeProcessing=true"));

    // Lab carries the full surface; hello/weather carry none of it.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (lc, lkt, lm) = generate(&lab).unwrap();
    assert!(lm.contains("android.intent.action.SEND"));
    assert!(lm.contains("android:pathPrefix=\"/android\""));
    assert!(lkt.contains("ACTION_CREATE_DOCUMENT"));
    assert!(lkt.contains("takePersistableUriPermission"));
    assert!(lkt.contains("configVerdict"));
    assert!(lkt.contains("permissionsVerdict"));
    assert!(lkt.contains("lifecycleVerdict"));
    assert!(lc.contains("shareTarget=declared"));
    assert!(lc.contains("deepLink=declared"));
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (_hc, hkt, hm) = generate(&hello).unwrap();
    assert!(!hm.contains("android.intent.action.SEND"));
    assert!(!hm.contains("BROWSABLE"));
    assert!(!hkt.contains("ACTION_OPEN_DOCUMENT"));
    assert!(!hkt.contains("ACTION_SEND"));
    assert!(!hm.contains("uses-permission"));
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, wkt, wm) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"), "weather fingerprint held");
    assert!(!wm.contains("android.intent.action.SEND"));
    assert!(!wm.contains("BROWSABLE"));
    assert!(!wkt.contains("ACTION_OPEN_DOCUMENT"));
    assert!(wm.contains("INTERNET"), "weather still network");
}

#[test]
fn concurrency_structured_tasks_generated() {
    // 0.10.0 spec §9: E1701-E1705, task/channel effect rows,
    // native pool generation only where tasks are declared.
    assert!(codes(include_str!("../examples/bad-spawn-draw.laghu")).contains(&"E1701"));
    assert!(codes(include_str!("../examples/bad-blocking-handler.laghu")).contains(&"E1702"));
    assert!(codes(include_str!("../examples/bad-task-state-capture.laghu")).contains(&"E1703"));
    assert!(codes(include_str!("../examples/bad-spawn-loop.laghu")).contains(&"E1704"));
    assert!(codes(include_str!("../examples/bad-channel-no-decl.laghu")).contains(&"E1705"));
    // Direct task call and bad delivery target are designed errors.
    let direct = "state S { x: Int = 0 } task t() -> Int { return 1 } screen M(state: S) { column { button(label = \"G\") { state.x = t() } } }";
    assert!(codes(direct).contains(&"E1701"));
    let no_target = "state S { x: Int = 0 } task t() -> Int { return 1 } screen M(state: S) { column { button(label = \"G\") { spawn t() } } }";
    assert!(codes(no_target).contains(&"E1703"));
    let wrong_type = "state S { x: String = \"\" } task t() -> Int { return 1 } screen M(state: S) { column { button(label = \"G\") { spawn t() -> state.x } } }";
    assert!(codes(wrong_type).contains(&"E1703"));
    let bg_spawn = "state S { x: Int = 0 } task t() -> Int { return 1 } background refresh every 3h { spawn t() -> state.x } screen M(state: S) { column { text(\"hi\") } }";
    assert!(codes(bg_spawn).contains(&"E1701"));
    let cap_bad = "state S { x: Int = 0 } channel mailbox capacity 0 screen M(state: S) { column { text(\"hi\") } }";
    assert!(codes(cap_bad).contains(&"E1705"));
    // Lab: table rows, runtime, poller, verdict surface.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let table = effect_table_text(&lab);
    assert!(table.contains("task parallelDemo [async]"), "{}", table);
    assert!(table.contains("task longDelayDemo [async, block]"), "{}", table);
    assert!(table.contains("channel mailbox capacity=16 [block]"), "{}", table);
    assert!(table.contains("screen.draw ConcurrencySection []"), "{}", table);
    assert!(table.contains("screen.handler ConcurrencySection [async]"), "{}", table);
    assert!(table.contains("screen.handler LabHome [allocate, async, facade, ffi, io]"), "{}", table); // run-all includes facade demos (Phase 1.5)
    let (c, kt, manifest) = generate(&lab).unwrap();
    assert!(c.contains("laghu_task_spawn"));
    assert!(c.contains("laghu_task_poll_ui"));
    assert!(c.contains("LAGHU_CHANNEL_CAPACITY 16"));
    assert!(c.contains("nativeTaskPoll"));
    assert!(c.contains("screenLeave"));
    assert!(c.contains("tasks=5"));
    assert!(kt.contains("external fun nativeTaskPoll()"));
    assert!(kt.contains("startTaskPoller"));
    assert!(kt.contains("runTaskUiTest"));
    assert!(kt.contains("taskLifecycleVerdict"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
    // Hello/weather: no task runtime, no poller externals;
    // weather fingerprint and fetch path held.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (hc, hkt, hmanifest) = generate(&hello).unwrap();
    assert!(!hc.contains("laghu_task_spawn"));
    assert!(!hkt.contains("nativeTaskPoll"));
    assert!(!hmanifest.contains("uses-permission"));
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, wkt, _wm) = generate(&weather).unwrap();
    assert!(!wc.contains("laghu_task_spawn"));
    assert!(!wkt.contains("nativeTaskPoll"));
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"), "weather fingerprint held");
    assert!(wkt.contains("fetchInFlight"));
}

#[test]
fn memory_interop_slice() {
    // 0.11.0 spec §4/§10: E1801-E1804, E1901-E1903, layout report,
    // arena/handle/extern generation in Lab only.
    assert!(codes(include_str!("../examples/bad-arena-escape.laghu")).contains(&"E1801"));
    assert!(codes(include_str!("../examples/bad-arena-draw.laghu")).contains(&"E1802"));
    assert!(codes(include_str!("../examples/bad-handle-state.laghu")).contains(&"E1803"));
    assert!(codes(include_str!("../examples/bad-extern-draw.laghu")).contains(&"E1901"));
    assert!(codes(include_str!("../examples/bad-extern-type.laghu")).contains(&"E1902"));
    assert!(codes(include_str!("../examples/bad-extern-source.laghu")).contains(&"E1903"));
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let layout = layout_report_text(&lab);
    assert!(layout.contains("record LabItem size=32 layout=soa pinned=no"), "{}", layout);
    assert!(layout.contains("pvNode size=272"));
    assert!(layout.contains("pool scratch capacity=64"));
    assert!(layout_report_json(&lab).contains("\"layout\""));
    let table = effect_table_text(&lab);
    assert!(table.contains("extern labCrc32 source=lab_native.c [ffi]"), "{}", table);
    assert!(table.contains("pool scratch capacity=64 [allocate]"));
    assert!(table.contains("fun labFfiDemo [ffi]"));
    assert!(table.contains("screen.draw MemorySection []"), "{}", table);
    let (c, kt, manifest) = generate(&lab).unwrap();
    assert!(c.contains("laghu_arena_begin"));
    assert!(c.contains("LAGHU_POOL_CAPACITY 64"));
    assert!(c.contains("extern long long labCrc32(const char* text);"));
    assert!(c.contains("extern long long laghuRustAdler(const char* text);"));
    assert!(c.contains("laghu_builtin_labAllocLeak"));
    assert!(c.contains("pool=scratch:64"));
    assert!(c.contains("externs=3"));
    assert!(kt.contains("external fun nativeLabJniWork(start: Long, count: Long): Long"));
    // 0.11.1 regression: JNI batching PASS is gated on the work
    // sums matching, and both shapes cover i=0..999 exactly.
    assert!(c.contains("laghu_builtin_labJniWork(long long start, long long count)"));
    assert!(kt.contains("val sumsMatch = perCallSum == batchedSum"));
    assert!(kt.contains("val pass = sumsMatch && batchedMs <= perCallMs"));
    assert!(kt.contains("work.invoke(this, k.toLong(), 1L)"));
    assert!(kt.contains("work.invoke(this, 0L, 1000L)"));
    assert!(!kt.contains("work.invoke(this, 1L)"));
    assert!(kt.contains("jniBatchVerdict"));
    assert!(kt.contains("nativeLabAllocStats()"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
    // Hello/weather: no arena/handle/extern surface at all;
    // weather fingerprint held.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (hc, hkt, hmanifest) = generate(&hello).unwrap();
    assert!(!hc.contains("laghu_arena_begin"));
    assert!(!hc.contains("LAGHU_POOL_CAPACITY"));
    assert!(!hc.contains("labCrc32"));
    assert!(!hkt.contains("external fun nativeLabJniWork"));
    assert!(!hmanifest.contains("uses-permission"));
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, _wkt, _wm) = generate(&weather).unwrap();
    assert!(!wc.contains("laghu_arena_begin"));
    assert!(!wc.contains("labCrc32"));
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"), "weather fingerprint held");
}

#[test]
fn run_all_interaction_defects_fixed() {
    // 0.12.1 device-found: run-all gate checksum drifted when
    // state already held mutated 10k items, and host idle counted
    // run-all's own async task deliveries. Gate/sharing now run
    // on isolated canonical local vectors; host idle opens only
    // after async deliveries settle (bookkeeping excluded).
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (c, kt, manifest) = generate(&lab).unwrap();
    assert!(c.contains("isolated=true stateItemsPreserved="), "gate isolation label");
    assert!(c.contains("checksum == 399537 && ms < 566.1 && state_preserved"));
    assert!(!c.contains("laghu_lab_ensure_10k"), "ensure-10k coupling removed");
    assert!(c.contains("restoredItems=%d statePreserved=%s"), "schema reset any-count");
    assert!(c.contains("whole current state; bytes vary"), "round-trip bytes labelled");
    assert!(c.contains("stateItemsRetained=%d"), "alloc retained label");
    // Host sequencing: settle before idle baseline; text/list and
    // quick verdict deliveries after the idle window.
    let settle = kt.find("awaitRunAllSettle()").unwrap();
    let idle_base = kt[settle..].find("val before = refreshes").unwrap() + settle;
    let text_list = kt.find("runTextTest(); runListTest()").unwrap();
    assert!(settle < idle_base && idle_base < text_list,
        "run-all idle sequencing: settle {} base {} text/list {}", settle, idle_base, text_list);
    assert!(kt.contains("bookkeepingRefreshes=") && kt.contains("excluded"));
    assert!(kt.contains("settleTimedOut="));
    assert!(kt.contains("runAllTaskActive()"));
    assert!(kt.contains("bridgeStateBytes="));
    // Save report to Downloads (0.12.1): one report text for
    // display/copy/save, createFile content parameter, dynamic
    // escaped pending payload, MediaStore + labelled SAF fallback,
    // timestamp filename, dedicated status field.
    for label in ["Laghu Lab report", "roundTrip:", "gate:", "sharing:",
                  "frame:", "effects:", "config:", "parallel:", "arena:",
                  "ffi:", "toolchain:", "gallery:", "context:", "host:",
                  "saveStatus:"] {
        assert!(c.contains(label), "report completeness label {}", label);
    }
    assert!(c.contains("laghu-lab-report-{timestamp}.txt"));
    assert!(c.contains("laghu_builtin_createFile(const char* name, const char* mime, const char* content)"));
    assert!(c.contains("laghu_builtin_saveToDownloads(const char* name, const char* mime, const char* content)"));
    assert!(c.contains("laghu_pending_put_escaped"));
    assert!(!c.contains("static char g_pending[8192]"), "pending queue dynamic");
    assert!(kt.contains("MediaStore.Downloads.EXTERNAL_CONTENT_URI"));
    assert!(kt.contains("Environment.DIRECTORY_DOWNLOADS"));
    assert!(kt.contains("yyyyMMdd-HHmmss"));
    assert!(kt.contains("via=SAF-fallback"));
    assert!(kt.contains("saved=Downloads/"));
    assert!(kt.contains("\"reportSave\" -> \"nativeSetRReportSave\""));
    assert!(kt.contains("unescapePending"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
    // Weather/hello: no task surface, fingerprints/permissions held.
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, wkt, wm) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"));
    assert!(!wkt.contains("nativeTaskActive"));
    assert!(wm.contains("versionCode=\"58\""));
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (_hc, hkt, hm) = generate(&hello).unwrap();
    assert!(!hkt.contains("nativeTaskActive"));
    assert!(!hm.contains("uses-permission"));
}

#[test]
fn phase2_dev_reload_history_preview_replay_docs() {
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (c, kt, manifest) = generate_dev(&lab, true).unwrap();
    assert!(manifest.contains("ReloadActivity") && manifest.contains(":reload"));
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    assert!(kt.contains("nativeReloadProbe") && kt.contains("pickReloadBundle"));
    assert!(kt.contains("stages=coldStart,idle,list10kLoaded,animation10s,afterGc"));
    assert!(kt.contains("forcedGc=false") && kt.contains("recordHistory"));
    // 0.16.1 crash regression: no state in Binder parcels.
    assert!(kt.contains("laghuStateInFile") && kt.contains("LaghuStateStore"));
    assert!(!kt.contains("outState.putString(\"state\""));
    assert!(!kt.contains("putExtra(Intent.EXTRA_TEXT, text)"));
    assert!(kt.contains("text.take(32768)") && kt.contains("safeCopy"));
    assert!(kt.contains("handover=private-files extras=marker-only"));
    // 0.16.2 hot-reload launch regression: bundle mode 0700,
    // deferred Throwable-caught load, own task, labelled errors.
    assert!(manifest.contains("taskAffinity=\"app.laghu.proto.reload\""));
    assert!(manifest.contains("launchMode=\"singleTop\""));
    assert!(kt.contains("OsConstants.O_CREAT") && kt.contains(", 448)"));
    assert!(kt.contains("setExecutable(true, false)"));
    assert!(kt.contains("catch (e: Throwable)") && kt.contains("reloadLoadError"));
    assert!(kt.contains("FLAG_ACTIVITY_CLEAR_TOP"));
    assert!(kt.contains("launchFailed=true error=\" + e.javaClass.name"));
    assert!(kt.contains("ensureNativeLoaded(this)"));
    assert!(!kt.contains("/data/user/0/app.laghu.proto/files/laghu-reload"));
    assert!(c.contains("LAGHU_RELOAD_PROBE"));
    let hello = check_source(&std::fs::read_to_string("examples/hello.laghu").unwrap()).unwrap();
    let (_, hkt, hmanifest) = generate(&hello).unwrap();
    assert!(!hmanifest.contains("ReloadActivity"));
    assert!(!hkt.contains("external fun nativeReloadProbe"));
    // Preview PNG magic + dimensions.
    let png = preview_png(&hello);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes([png[16],png[17],png[18],png[19]]), 720);
    // Replay deterministic + sha256 known vector.
    assert_eq!(sha256_hex_bytes(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let state = "state-v0\n";
    let h = sha256_hex_bytes(state.as_bytes());
    let b64 = "c3RhdGUtdjAK"; // base64("state-v0\n")
    let hist = format!("laghu-history v1 entries=1 ringCap=32\n0\t1700000000000\t\t{}\t{}\t{}\n",
        h, state.len(), b64);
    let r1 = replay_history(&hist).unwrap();
    assert_eq!(r1, replay_history(&hist).unwrap());
    assert!(r1.contains("chainValid=true"));
    assert!(replay_history(&hist.replace(&h, &"0".repeat(64))).is_err());
}

#[test]
fn phase26_memory_diet_history_chain_matched() {
    // 0.17.0 Phase 2.6: history chain fix (the maintainer chainValid=false),
    // baseline breakdown, cheap wins, matched comparison app.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (_c, kt, manifest) = generate_dev(&lab, true).unwrap();
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    // History: inter-process file lock, fresh read, caps.
    for needle in ["raf.channel.lock()", "fullStateCapBytes=16384",
                   "fileCapBytes=262144", "serialized.length <= 16384",
                   "ringHeadPrev=", "history.log.tmp"] {
        assert!(kt.contains(needle), "history diet needle {}", needle);
    }
    assert!(!kt.contains("historySeq"), "stale per-process seq cache removed");
    assert!(!kt.contains("val stored = if (serialized.length <= 65536)"), "64KB full-state cap gone");
    // Breakdown categories + verdict retention cap + list diet.
    for needle in ["memoryBreakdown", "summary.graphics", "summary.java-heap",
                   "summary.native-heap", "summary.code", "otherPssKb=",
                   "verdictRetentionCap=1000", "isScrollingCacheEnabled = false"] {
        assert!(kt.contains(needle), "breakdown/diet needle {}", needle);
    }
    // Hash-only chain (the maintainer's shape: all entries hash-only) is
    // valid when prev links + seq advance by 1; corruption is not.
    let h1 = sha256_hex_bytes(b"big-state-1");
    let h2 = sha256_hex_bytes(b"big-state-2");
    let h3 = sha256_hex_bytes(b"big-state-3");
    let hist = format!("laghu-history v1 entries=3 ringCap=32\n\
            20\t1700000000000\t{}\t{}\t427092\thash-only-labelled\n\
            21\t1700000001000\t{}\t{}\t427100\thash-only-labelled\n\
            22\t1700000002000\t{}\t{}\t427200\thash-only-labelled\n",
        "a".repeat(64), h1, h1, h2, h2, h3);
    let r = replay_history(&hist).unwrap();
    assert!(r.contains("chainValid=true") && r.contains("hashOnly=3"), "{}", r);
    // Interleaved-writer corruption: duplicate seq / broken prev.
    assert!(replay_history(&hist.replace("\n21\t", "\n20\t")).is_err(),
        "duplicate seq must fail");
    let broken = hist.replacen(&format!("\t{}\t{}\t427100", h1, h2),
        &format!("\t{}\t{}\t427100", "b".repeat(64), h2), 1);
    assert!(replay_history(&broken).is_err(), "broken prev link must fail");
    // Matched Laghu app checks + generates with protocol surface,
    // no permissions, no reload surface in release build.
    let matched = check_source(&std::fs::read_to_string("examples/matched.laghu").unwrap()).unwrap();
    let (_mc, mkt, mmanifest) = generate(&matched).unwrap();
    assert!(mmanifest.contains("Laghu Matched"));
    assert!(!mmanifest.contains("uses-permission"), "matched: no permissions");
    assert!(!mmanifest.contains("ReloadActivity"));
    assert!(mkt.contains("stages=coldStart,idle,list10kLoaded,animation10s,afterGc"));
    assert!(mkt.contains("memoryBreakdownVerdict"));
    // Weather/hello get breakdown stub only, fingerprints held.
    let weather = check_source(&std::fs::read_to_string("examples/weather.laghu").unwrap()).unwrap();
    let (wc, wkt, _wm) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"));
    assert!(wkt.contains("memoryBreakdown declared=false"));
}

#[test]
fn native_extern_audit_declared_vs_defined() {
    // 0.17.1 regression (the maintainer device crash): Matched host
    // declared/called nativeLabAllocStats (memoryScenario) but
    // C symbol was Lab-only -> UnsatisfiedLinkError at scenario
    // end. Audit EVERY example: each Kotlin external (MainActivity
    // + LaghuBridge) and each reflective native lookup must have
    // a defined JNI symbol in generated C.
    fn extern_names(kt: &str) -> Vec<String> {
        let mut v = Vec::new();
        for line in kt.lines() {
            if let Some(pos) = line.find("external fun ") {
                let rest = &line[pos + 13..];
                let name: String = rest.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !name.is_empty() { v.push(name); }
            }
        }
        v
    }
    for (app, src, dev) in [
        ("hello", include_str!("../examples/hello.laghu"), false),
        ("weather", include_str!("../examples/weather.laghu"), false),
        ("lab", include_str!("../examples/lab.laghu"), false),
        ("lab-dev", include_str!("../examples/lab.laghu"), true),
        ("matched", include_str!("../examples/matched.laghu"), false),
        ("library", include_str!("../examples/library.laghu"), false),
        ("tracker", include_str!("../examples/tracker.laghu"), false),
    ] {
        let prog = if app.starts_with("lab") { load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap() } else { check_source(src).unwrap() };
        let (c, kt, manifest) = generate_dev(&prog, dev).unwrap();
        assert!(manifest.contains("versionCode=\"58\"")
            && manifest.contains("versionName=\"0.31.0\""), "{} version", app);
        let (main_kt, bridge_kt) = match kt.split_once("object LaghuBridge") {
            Some((a, b)) => (a, b),
            None => (kt.as_str(), ""),
        };
        for name in extern_names(main_kt) {
            assert!(c.contains(&format!(
                "Java_app_laghu_proto_MainActivity_{}(", name)),
                "{}: MainActivity external {} declared, no C symbol", app, name);
        }
        for name in extern_names(bridge_kt) {
            assert!(c.contains(&format!(
                "Java_app_laghu_proto_LaghuBridge_{}(", name)),
                "{}: LaghuBridge external {} declared, no C symbol", app, name);
        }
        // Reflective lookups (getMethod("native...")) likewise.
        let mut i = 0;
        while let Some(pos) = kt[i..].find("getMethod(\"native") {
            let start = i + pos + 11;
            let name: String = kt[start..].chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            // Reflective optional surface: either undeclared in
            // Kotlin (guarded NoSuchMethodException, labelled) or
            // declared AND defined. Declared-without-defined is
            // the crash class (UnsatisfiedLinkError escapes
            // catch Exception).
            if main_kt.contains(&format!("external fun {}(", name)) {
                assert!(c.contains(&format!(
                    "Java_app_laghu_proto_MainActivity_{}(", name)),
                    "{}: reflective {} declared, no C symbol", app, name);
            }
            i = start + 1;
        }
    }
    // Matched specifically: symbol present + Throwable guard.
    let matched = check_source(include_str!("../examples/matched.laghu")).unwrap();
    let (mc, mkt, _) = generate(&matched).unwrap();
    assert!(mkt.contains("external fun nativeLabAllocStats(): String"));
    assert!(mc.contains("Java_app_laghu_proto_MainActivity_nativeLabAllocStats("));
    assert!(mc.contains("static const char* laghu_builtin_labAllocStats(void) {"),
        "builtin definition, not just JNI wrapper");
    assert!(mkt.contains("catch (e: Throwable)"), "Error guard, not Exception");
    assert!(mkt.contains("PARTIAL allocStats=unavailable"));
    assert!(mkt.contains("val pass = frames > 100 && allocOk"));
    // 0.18.0 regression (the maintainer device SIGSEGV): host JNI calls
    // arrive on UI + executor threads; every MainActivity JNI
    // entry point except the stateless reload probe must hold
    // the recursive guard, verdict cap must fit state buffers,
    // allocStats varargs must be long long even with no tasks.
    assert!(mc.contains("PTHREAD_MUTEX_RECURSIVE"));
    assert!(mc.contains("char rMemAfterGc[1024];"));
    assert!(mkt.contains("verdictRetentionCap=1000"));
    assert!(!mc.contains("tasksSpawned=%lld arena=%lld handles=%lld \"\n        \"frees")
        || mc.contains(", 0LL,"));
    let jni_defs = mc.lines().filter(|l| l.starts_with("JNIEXPORT")
        && l.contains("JNICALL Java_app_laghu_proto_MainActivity_")).count();
    let guards = mc.matches("LAGHU_JNI_GUARD;").count();
    assert!(guards + 1 >= jni_defs,
        "guards {} vs MainActivity JNI defs {} (reload probe exempt)",
        guards, jni_defs);
}

#[test]
fn phase3_library_surface() {
    // Phase 3 first real app: SAF scan metadata only, Atomic
    // explicit-intent launch, grid/select/cover, interning.
    let src = include_str!("../examples/library.laghu");
    let prog = check_source(src).unwrap();
    let (c, kt, manifest) = generate(&prog).unwrap();
    for needle in ["laghu_builtin_pickLibraryFolder", "laghu_builtin_launchAtomic",
                   "laghu_builtin_containsText", "nativeImportLibrary",
                   "nativeMarkLibraryPlayed", "internedSystems=",
                   "sharedSystemStrings=", "preservedByUri=true", "romBytesRead=0",
                   "\\x02\" \"cover:"] {
        assert!(c.contains(needle), "native.c missing {}", needle);
    }
    for needle in ["ACTION_OPEN_DOCUMENT_TREE", "takePersistableUriPermission",
                   "buildChildDocumentsUriUsingTree", "nativeImportLibrary",
                   "setClassName(\"app.atomic\", \"app.atomic.MainActivity\")",
                   "FLAG_GRANT_READ_URI_PERMISSION", "fallback=chooser",
                   "GridView", "setOnItemClickListener", "LruCache",
                   "cover: placeholder", "extensions=gba,gb,gbc,zip,7z"] {
        assert!(kt.contains(needle), "MainActivity.kt missing {}", needle);
    }
    // 0.20.0 regression: C hex escapes are greedy — "\x02cover:"
    // compiles to ',' + "over:" ('c' is a hex digit), garbling
    // the placeholder on device. Generated C must use string
    // concatenation "\x02" "cover:%s", and no generated C may
    // carry a \x escape followed by a third hex digit.
    assert!(c.contains(r#"\x02" "cover:%s"#), "safe split cover marker");
    assert!(!c.contains(r"\x02cover:"), "unsafe greedy hex escape");
    let weather_c = generate(&check_source(
        include_str!("../examples/weather.laghu")).unwrap()).unwrap().0;
    let lab_c = generate(&load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap()).unwrap().0;
    let hello_c = generate(&check_source(
        include_str!("../examples/hello.laghu")).unwrap()).unwrap().0;
    for (app, gen_c) in [("library", &c), ("weather", &weather_c),
                         ("lab", &lab_c), ("hello", &hello_c)] {
        let bytes = gen_c.as_bytes();
        let mut i = 0;
        while i + 3 < bytes.len() {
            if bytes[i] == b'\\' && bytes[i + 1] == b'x'
                && bytes[i + 2].is_ascii_hexdigit()
                && bytes[i + 3].is_ascii_hexdigit() {
                assert!(i + 4 >= bytes.len()
                    || !bytes[i + 4].is_ascii_hexdigit(),
                    "{} generated C: greedy \\x escape at byte {}", app, i);
            }
            i += 1;
        }
    }
    assert!(manifest.contains("Laghu Library"));
    assert!(!manifest.contains("uses-permission"), "library: SAF grant, no permissions");
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    // Host scan must never open game bytes: only cover decode
    // opens an input stream, in the adapter.
    assert_eq!(kt.matches("openInputStream").count(), 3, "cover bounds+decode + unreachable pickFile host stub; scan opens nothing");
    for (bad, code) in [
        (include_str!("../examples/bad-library-shape.laghu"), "E3301"),
        (include_str!("../examples/bad-list-select.laghu"), "E3302"),
        (include_str!("../examples/bad-cover.laghu"), "E3302"),
    ] {
        assert!(codes(bad).contains(&code), "expected {} in {:?}", code, codes(bad));
    }
    // Lab verdict + gallery carry the new surface.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let (_lc, lkt, _lm) = generate(&lab).unwrap();
    assert!(lkt.contains("PASS library surface"));
    assert!(lkt.contains("nativeSetRLibrary"));
    // Weather/hello carry no library host surface.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let (_hc, hkt, _hm) = generate(&hello).unwrap();
    assert!(!hkt.contains("ACTION_OPEN_DOCUMENT_TREE"));
    assert!(!hkt.contains("setClassName(\"app.atomic\""));
}

#[test]
fn toolchain_slice_fix_context_preview_fmt_gallery() {
    // 0.12.0 spec §11.9: fix/context/preview/fmt, check cache,
    // hot-reload simulation, complete error gallery.
    // fix: label + target repaired, then checks clean.
    let bad = include_str!("../examples/bad-missing-label.laghu");
    let diags = check_source(bad).err().unwrap();
    let (fixed, applied, skipped) = apply_fixes(bad, &diags);
    assert_eq!(applied.len(), 2, "{:?} {:?}", applied, skipped);
    assert!(check_source(&fixed).is_ok(), "{}", fixed);
    // fix: missing facade/labResult fields stubbed, not invented logic.
    let no_lab = "state A { x: Int = 0 } screen H(state: A) { column { button(label = \"T\") { hostTest(\"idle\") } } }";
    let (fixed2, applied2, _) = apply_fixes(no_lab, &check_source(no_lab).err().unwrap());
    assert_eq!(applied2.len(), 1);
    assert!(check_source(&fixed2).is_ok(), "{}", fixed2);
    // fix: non-machine-applicable diagnostics are skipped, labelled.
    let draw_io = include_str!("../examples/bad-draw-io.laghu");
    let (_, _applied3, skipped3) = apply_fixes(draw_io, &check_source(draw_io).err().unwrap());
    assert!(skipped3.iter().any(|x| x.contains("E2001") && x.contains("not machine-applicable")), "{:?}", skipped3);
    // context: smaller than source, target filter works.
    let weather_src = include_str!("../examples/weather.laghu");
    let weather = check_source(weather_src).unwrap();
    let dump = context_dump(&weather, None);
    assert!(dump.len() < weather_src.len(), "context {} vs source {}", dump.len(), weather_src.len());
    assert!(dump.contains("state WeatherState"));
    assert!(dump.contains("effects screen.draw.Weather []"));
    let lab_src = include_str!("../examples/lab.laghu");
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).unwrap();
    let targeted = context_dump(&lab, Some("ToolchainSection"));
    assert!(targeted.contains("screen ToolchainSection"));
    assert!(!targeted.contains("screen StateSection"));
    assert!(targeted.len() * 10 < lab_src.len());
    // preview: view + accessibility trees, host labelled.
    let hello = check_source(include_str!("../examples/hello.laghu")).unwrap();
    let preview = preview_dump(&hello);
    assert!(preview.contains("host preview (no device"));
    assert!(preview.contains("accessibility tree:"));
    assert!(preview.contains("button \"Increment\""));
    // fmt: idempotent on every example, positives still check.
    for src in [include_str!("../examples/hello.laghu"),
                include_str!("../examples/weather.laghu"),
                include_str!("../examples/lab.laghu"),
                include_str!("../examples/bad-missing-label.laghu")] {
        let once = format_source(src);
        assert_eq!(format_source(&once), once, "fmt not idempotent");
    }
    assert!(check_source(&format_source(weather_src)).is_ok());
    // Phase 6 fuzz regression: leading close braces at depth 0
    // panicked fmt (negative depth cast to usize); brace-bomb
    // indent is capped. Neither may panic.
    assert!(format_source("}\n}\nhello\n").contains("hello"));
    let bomb = "{".repeat(100000);
    assert!(format_source(&bomb).len() < 200000);
    assert!(load_program_file("examples/lab.laghu").is_ok());
    // Gallery: every E-code literal in this file has a fix entry,
    // and every entry has non-empty fix text.
    assert_eq!(ERROR_CODE_FIXES.len(), 101);
    for (code, fix) in ERROR_CODE_FIXES { assert!(!fix.is_empty(), "{}", code); }
    let own = include_str!("main.rs");
    let mut i = 0;
    while let Some(pos) = own[i..].find("\"E") {
        let start = i + pos + 1;
        let code: String = own[start..].chars().take(5).collect();
        if code.len() == 5 && code[1..].chars().all(|c| c.is_ascii_digit()) {
            assert!(ERROR_CODE_FIXES.iter().any(|(c, _)| *c == code),
                "error code {} missing from gallery/fix table", code);
        }
        i = start + 1;
    }
    // Hot-reload simulation: preserved/added/removed/reset labelled.
    let v1 = "state S { count: Int = 0, name: String = \"a\", old: Int = 1 } screen H(state: S) { column { text(state.name) } }";
    let v2 = "state S { count: Int = 0, name: Int = 0, extra: Bool = false } screen H(state: S) { column { text(\"x\") } } screen Extra(state: S) { column { text(\"y\") } }";
    let sim = hot_reload_sim(v1, v2).unwrap();
    assert!(sim.contains("preserved=[count]"), "{}", sim);
    assert!(sim.contains("addedDefaults=[extra]"), "{}", sim);
    assert!(sim.contains("removedDropped=[old]"), "{}", sim);
    assert!(sim.contains("typeChangedReset=[name]"), "{}", sim);
    assert!(sim.contains("deviceHotReload=not-built"), "{}", sim);
    // Generated Lab constants + verdicts; weather/hello held.
    let (c, kt, manifest) = generate(&lab).unwrap();
    assert!(kt.contains("toolchainInfo"));
    assert!(kt.contains("hostShrink=r8"), "Phase 1.4 host diet constant");
    assert!(kt.contains("galleryCodes=101"));
    assert!(kt.contains("toolchainVerdict()"));
    assert!(kt.contains("galleryVerdict()"));
    assert!(kt.contains("hotReloadVerdict()"));
    assert!(kt.contains("contextVerdict()"));
    assert!(kt.contains("hotReload devBuild="));
    assert!(c.contains("nativeSetRToolchain"));
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""));
    let (wc, _wkt, wm) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"), "weather fingerprint held");
    assert!(!wm.contains("POST_NOTIFICATIONS"));
    let (_hc, _hkt, hm) = generate(&hello).unwrap();
    assert!(!hm.contains("uses-permission"));
}
#[test]
fn checker_depth_phase13_expression_typing() {
    // Negative examples: one designed code each, gallery fix entry.
    for (src, code) in [
        (include_str!("../examples/bad-type-mismatch.laghu"), "E3201"),
        (include_str!("../examples/bad-unknown-field.laghu"), "E3202"),
        (include_str!("../examples/bad-arity.laghu"), "E3203"),
        (include_str!("../examples/bad-condition.laghu"), "E3204"),
        (include_str!("../examples/bad-return-type.laghu"), "E3205"),
        (include_str!("../examples/bad-optional.laghu"), "E3206"),
        (include_str!("../examples/bad-cap-misuse.laghu"), "E3207"),
        (include_str!("../examples/bad-unknown-type.laghu"), "E3208"),
    ] {
        assert!(codes(src).contains(&code), "expected {} in {:?}", code, codes(src));
        assert!(ERROR_CODE_FIXES.iter().any(|(c, _)| *c == code), "fix entry {}", code);
    }
    assert_eq!(ERROR_CODE_FIXES.len(), 101);
    // Previously-C-failing ill-typed snippets now get E-codes.
    let base = "state S { count: Int = 0, name: String = \"x\", flag: Bool = true, ratio: F64 = 1, items: List<Int> = [] } ";
    let screen = |body: &str| format!(
        "{}screen M(state: S) {{ column {{ text(state.name) button(label = \"Go\") {{ {} }} }} }}",
        base, body);
    for (src, code) in [
        (screen("state.count = missing + 1"), "E1301"), // unknown name
        (screen("state.name = state.name + \"!\""), "E3201"), // string +
        (screen("state.count = state.flag + 1"), "E3201"), // Bool arithmetic
        (screen("state.count = state.items[\"a\"]"), "E3201"), // String index
        (screen("state.name = \"hi ${state.nope}\""), "E3202"), // template field
        (screen("state.items.frobnicate()"), "E3202"), // unknown list method
        (screen("val n: Int = \"s\""), "E3201"), // val annotation
        (screen("val n: Banana = 1"), "E3208"), // unknown annotation type
        (screen("while (state.name) { state.count = 1 }"), "E3204"),
        (screen("if (state.flag && state.count) { state.count = 1 }"), "E3204"),
        (screen("state.count = len(state.count)"), "E3201"),
        ("state S { count: Int = 0 } screen M(state: S) { column { button(label = state.count) { state.count = 1 } } }".into(), "E3201"),
        ("state S { count: Int = \"zero\" } screen M(state: S) { column { text(\"x\") } }".into(), "E3201"),
        ("state S { count: Int = 0 } fun f(inout state: S) { when (state.count) { else -> state.count = 1 } } screen M(state: S) { column { text(\"x\") } }".into(), "E3201"),
        ("enum Units { Fahrenheit, Celsius } enum Mode { Auto, Manual } state S { units: Units = Fahrenheit, x: String = \"\" } fun f(inout state: S) { when (state.units) { Auto -> state.x = \"a\" else -> state.x = \"b\" } } screen M(state: S) { column { text(state.x) } }".into(), "E3202"),
        ("state S { ratio: F64 = 1 } task t() -> String { return \"s\" } screen M(state: S) { column { text(\"x\") button(label = \"G\") { spawn t() -> state.ratio } } }".into(), "E3201"),
        ("record Item { id: Int = 0, title: String = \"\" } state S { items: List<Item> = [] } screen M(state: S) { column { text(\"x\") button(label = \"G\") { state.items.append(Item(id = \"a\")) } } }".into(), "E3201"),
        ("record Item { id: Int } state S { items: List<Item> = [] } screen M(state: S) { column { text(\"x\") button(label = \"G\") { state.items.append(Item()) } } }".into(), "E3203"),
        ("state S { x: String = \"\" } fun f(inout state: S, cap location: Location) { state.x = \"y\" } screen M(state: S) { column { text(state.x) button(label = \"G\") { f(state, 1) } } }".into(), "E3207"),
        ("state S { maybe: Int? = 3, count: Int = 0 } screen M(state: S) { column { text(\"x\") button(label = \"G\") { state.count = state.maybe } } }".into(), "E3206"),
        ("state S { x: String = \"\" } fun f(state: S) -> Int { return } screen M(state: S) { column { text(state.x) } }".into(), "E3205"),
        ("state S { x: String = \"\" } fun f(state: S) { return 1 } screen M(state: S) { column { text(state.x) } }".into(), "E3205"),
        ("notification alerts { channel = \"a\", name = \"A\" } state S { x: String = \"\" } screen M(state: S) { column { text(state.x) button(label = \"G\") { notify(\"only\") } } }".into(), "E3203"),
        ("extern \"C\" fun crc(text: String) -> Int source \"x.c\" state S { count: Int = 0 } screen M(state: S) { column { text(\"x\") button(label = \"G\") { state.count = crc(1) } } }".into(), "E3201"),
    ] {
        assert!(codes(&src).contains(&code),
            "expected {} for {:?}, got {:?}", code, src, codes(&src));
    }
    // Positives still check clean and generate C: enums (bare and
    // qualified), optional widening, templates, named arguments,
    // record constructors, list rows, Int -> F64 widening.
    let ok = "enum Units { Fahrenheit, Celsius } \
                  record Item { id: Int = 0, title: String = \"\" } \
                  state S { units: Units = Units.Celsius, items: List<Item> = [], ratio: F64 = 1, maybe: Int? = 3, name: String = \"x\" } \
                  fun label(state: S) -> String { when (state.units) { Fahrenheit -> return \"F\" Celsius -> return \"C\" } return \"?\" } \
                  fun greet(name: String, punct: String) -> String { return \"${name}${punct}\" } \
                  screen M(state: S) { column { text(label(state)) text(greet(punct = \"!\", name = state.name)) \
                    text(\"n=${state.items.count} ratio=${state.ratio}\") \
                    list(state.items) { text(item.title) } \
                    button(label = \"G\") { state.items.append(Item(id = 1, title = \"a\")) state.ratio = state.ratio + 1 state.maybe = 4 val held: Int? = 5 state.maybe = held } } }";
    let prog = check_source(ok).unwrap_or_else(|d| panic!("{:?}",
        d.iter().map(|x| (x.code, x.message.clone())).collect::<Vec<_>>()));
    let (c, _kt, _manifest) = generate(&prog).unwrap();
    assert!(c.contains("laghu_label"), "generated C keeps typed positives");
}

#[test]
fn facade_extension_points_phase15() {
    // Lab declares both demos; effects propagate with the facade
    // marker, and the effect table carries facade rows.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab should check");
    assert!(lab.effects["labDeviceInfo"].contains("facade"));
    assert!(lab.effects["labVibrate"].contains("facade"));
    assert!(lab.effects["labVibrate"].contains("io"));
    assert!(lab.effects["labFacadeDemo"].contains("facade"), "caller effects propagate");
    assert!(lab.effects["labFacadeVibrateDemo"].contains("io"));
    let table = effect_table_text(&lab);
    assert!(table.contains("facade labDeviceInfo into=rFacade [facade]"), "{}", table);
    assert!(table.contains(
        "facade labVibrate into=rFacadeVibrate permission=android.permission.VIBRATE [facade, io]"));
    assert!(table.contains("screen.handler InteropSection [facade, ffi, io]"));
    assert!(table.contains("screen.draw InteropSection []"), "draw stays pure");
    let context = context_dump(&lab, None);
    assert!(context.contains("facade labDeviceInfo() -> String into rFacade effects=[facade]"));
    assert!(context.contains("permission=android.permission.VIBRATE"));

    // Generated bridge + dispatch + slot + manifest permission.
    let (c, kt, manifest) = generate(&lab).unwrap();
    for needle in ["laghu_facade_labDeviceInfo(void)",
                   "laghu_facade_labVibrate(long long ms)",
                   "facade:labDeviceInfo", "facade:labVibrate",
                   "facades=3 facadeNames=labDeviceInfo,labVibrate,labPlay",
                   "nativeSetRFacade", "nativeSetRFacadeVibrate"] {
        assert!(c.contains(needle), "lab C missing {}", needle);
    }
    for needle in ["handleFacadeRequest(parts)",
                   "object LaghuFacade",
                   "fun labDeviceInfo(context: Context): String",
                   "Build.MANUFACTURER", "Build.MODEL",
                   "fun labVibrate(context: Context, ms: Long): String",
                   "VibrationEffect.createOneShot",
                   "nativeSetRFacade(LaghuFacade.labDeviceInfo(this))",
                   "nativeSetRFacadeVibrate(LaghuFacade.labVibrate(this, ms))",
                   "checkSelfPermission(\"android.permission.VIBRATE\")",
                   "PARTIAL facade labVibrate permission=android.permission.VIBRATE granted=false",
                   "import android.os.Vibrator"] {
        assert!(kt.contains(needle), "lab Kotlin missing {}", needle);
    }
    assert_eq!(manifest.matches("android.permission.VIBRATE").count(), 1,
        "declared facade permission generated exactly once");
    assert!(manifest.contains("versionCode=\"58\""));
    assert!(manifest.contains("versionName=\"0.31.0\""), "version 0.14.0 Phase 1");

    // Hello/weather declare no facade: no bridge, dispatch, slot,
    // or permission is generated for them.
    for src in [include_str!("../examples/hello.laghu"),
                include_str!("../examples/weather.laghu")] {
        let prog = check_source(src).expect("example should check");
        let (c, kt, manifest) = generate(&prog).unwrap();
        for needle in ["LaghuFacade", "handleFacadeRequest", "facade:", "laghu_facade_"] {
            assert!(!c.contains(needle), "C must not carry {} without a declaration", needle);
            assert!(!kt.contains(needle), "Kotlin must not carry {} without a declaration", needle);
        }
        assert!(!manifest.contains("VIBRATE"));
        assert!(!effect_table_text(&prog).contains("facade "));
    }
    let weather = check_source(include_str!("../examples/weather.laghu")).unwrap();
    let (wc, _wkt, _wm) = generate(&weather).unwrap();
    assert!(wc.contains("laghustate1:9aaeda4f4e286ca0"), "weather fingerprint held");

    // Unknown facade name: labelled stub slot, never a fake pass.
    let stub_src = "facade fun mysteryThing(n: Int) -> String into r effects [io] \
                        state S { r: String = \"\" } \
                        screen M(state: S) { column { text(state.r) \
                        button(label = \"G\") { mysteryThing(1) } } }";
    let stub = check_source(stub_src).expect("unknown facade still declares clean");
    let (_c, kt, _m) = generate(&stub).unwrap();
    assert!(kt.contains("PARTIAL facade mysteryThing stub-not-implemented"), "{}", kt);
    assert!(kt.contains("nativeSetR(LaghuFacade.mysteryThing(this, n))"));

    // Negatives: designed codes, gallery fix entries.
    for (src, code) in [
        (include_str!("../examples/bad-facade-decl.laghu"), "E2301"),
        (include_str!("../examples/bad-facade-permission.laghu"), "E2301"),
        (include_str!("../examples/bad-facade-duplicate.laghu"), "E2301"),
        (include_str!("../examples/bad-facade-draw.laghu"), "E2302"),
        (include_str!("../examples/bad-facade-background.laghu"), "E2302"),
        (include_str!("../examples/bad-facade-field.laghu"), "E2303"),
        (include_str!("../examples/bad-facade-field-type.laghu"), "E2303"),
    ] {
        assert!(codes(src).contains(&code), "expected {} in {:?}", code, codes(src));
        assert!(ERROR_CODE_FIXES.iter().any(|(c, _)| *c == code), "fix entry {}", code);
    }
    assert_eq!(ERROR_CODE_FIXES.len(), 101);
    let base = "state S { r: String = \"\", n: Int = 0 } ";
    for (src, code) in [
        // widget context
        (format!("facade fun f() -> String into r effects [] {} widget W {{ text(f()) }} screen M(state: S) {{ column {{ text(state.r) }} }}", base), "E2302"),
        // task context
        (format!("facade fun f() -> String into r effects [] {} task t() -> Int {{ val x = f() return 1 }} screen M(state: S) {{ column {{ text(state.r) button(label = \"G\") {{ spawn t() -> state.n }} }} }}", base), "E2302"),
        // missing into for a value return
        (format!("facade fun f() -> String effects [] {} screen M(state: S) {{ column {{ text(state.r) button(label = \"G\") {{ f() }} }} }}", base), "E2303"),
        // into on a Unit facade
        (format!("facade fun f() into r effects [io] {} screen M(state: S) {{ column {{ text(state.r) button(label = \"G\") {{ f() }} }} }}", base), "E2303"),
        // block is not declarable (dispatch runs on the UI thread)
        (format!("facade fun f() -> String into r effects [block] {} screen M(state: S) {{ column {{ text(state.r) button(label = \"G\") {{ f() }} }} }}", base), "E2301"),
        // non-plain parameter / return
        (format!("facade fun f(xs: List<Int>) -> String into r effects [] {} screen M(state: S) {{ column {{ text(state.r) }} }}", base), "E2301"),
        // F64 return is declarable (seam 0.2); delivering it into
        // a String field is the E2303 mismatch.
        (format!("facade fun f() -> F64 into r effects [] {} screen M(state: S) {{ column {{ text(state.r) }} }}", base), "E2303"),
        // colliding with a compiler intrinsic
        (format!("facade fun notify() -> String into r effects [] {} screen M(state: S) {{ column {{ text(state.r) }} }}", base), "E2301"),
        // call-site typing still applies to facades
        (format!("facade fun f(ms: Int) -> String into r effects [io] {} screen M(state: S) {{ column {{ text(state.r) button(label = \"G\") {{ f() }} }} }}", base), "E3203"),
        (format!("facade fun f(ms: Int) -> String into r effects [io] {} screen M(state: S) {{ column {{ text(state.r) button(label = \"G\") {{ f(\"x\") }} }} }}", base), "E3201"),
    ] {
        assert!(codes(&src).contains(&code),
            "expected {} for {:?}, got {:?}", code, src, codes(&src));
    }
}

#[test]
fn memory_startup_size_budgets_phase16_17() {
    assert!(codes(include_str!("../examples/bad-memory-budget.laghu")).contains(&"E2401"));
    assert!(codes(include_str!("../examples/bad-alloc-budget.laghu")).contains(&"E2402"));
    assert!(codes(include_str!("../examples/bad-size-budget.laghu")).contains(&"E2403"));
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (_c, kt, _m) = generate(&lab).unwrap();
    for needle in ["budgetPssCapMb = 256L", "budgetHeapCapMb = 128L",
        "budgetHandlerAllocBytes = 1048576L", "budgetColdStartCapMs = 2000L",
        "budgetApkCapKb = 512L", "memoryBudgetVerdict", "startupBudgetVerdict",
        "nativeSetRMemoryBudget", "nativeSetRStartupBudget"] {
        assert!(kt.contains(needle), "missing {}", needle);
    }
    assert_eq!(ERROR_CODE_FIXES.len(), 101);
    // Weather/hello declare no memory/size caps: constants -1.
    for src in [include_str!("../examples/weather.laghu"), include_str!("../examples/hello.laghu")] {
        let prog = check_source(src).expect("checks");
        let (_c, kt, _m) = generate(&prog).unwrap();
        assert!(kt.contains("budgetPssCapMb = -1L"));
    }
}

#[test]
fn phase3_memory_machinery_trim_pool_async_cover() {
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (c, kt, manifest) = generate(&lab).unwrap();
    for needle in ["labMemoryMachinery", "soaStored=true", "internUnique=",
        "zeroCopyCopies=0", "fragFreePct=", "M_PURGE", "laghu_trim_native",
        "nativeTrimMemory"] {
        assert!(c.contains(needle), "C missing {}", needle);
    }
    for needle in ["onTrimMemory", "trimMemoryNow", "nativeTrimMemory",
        "poolReused", "trimPool", "loadCoverAsync", "coverAsyncDecodes",
        "trimCoverCache", "nativeSetRTrim"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    let lib = check_source(include_str!("../examples/library.laghu")).expect("library checks");
    let (_c2, kt2, _m2) = generate(&lib).unwrap();
    assert!(kt2.contains("loadCoverAsync"), "detail/row async cover");
    // hello: trim JNI present, no canvas/list surface leaked
    let hello = check_source(include_str!("../examples/hello.laghu")).expect("hello checks");
    let (hc, hkt, _hm) = generate(&hello).unwrap();
    assert!(hc.contains("nativeTrimMemory") && hkt.contains("nativeTrimMemory"));
    assert!(!hkt.contains("LaghuCanvasView") && !hkt.contains("LaghuListAdapter"));
    // explain-layout stored SoA proof line
    let layout = layout_report_text(&lib);
    assert!(layout.contains("soaColumns=stored"), "layout: {}", layout);
}
#[test]
fn phase3_tracker_form_factors() {
    let tracker = check_source(include_str!("../examples/tracker.laghu")).expect("tracker checks");
    let (c, kt, manifest) = generate(&tracker).unwrap();
    for needle in ["laghu_builtin_todayDay", "nativeBackgroundRefresh"] {
        assert!(c.contains(needle), "tracker C missing {}", needle);
    }
    for needle in ["class LaghuRefreshJob", "posted=", "permissionDenied=",
        "exactAlarm=false", "onItemSelectedListener", "isFocusable = true",
        "gridColumns", "formFactor="] {
        assert!(kt.contains(needle), "tracker host missing {}", needle);
    }
    assert!(!kt.contains("nativeGetLatMicro"), "generic job, no weather surface");
    assert!(manifest.contains("POST_NOTIFICATIONS"));
    assert!(manifest.contains("RECEIVE_BOOT_COMPLETED"));
    assert!(!manifest.contains("ACCESS_NETWORK_STATE"), "no network constraint");
    assert!(!manifest.contains("INTERNET"));
    assert!(manifest.contains("LEANBACK_LAUNCHER"));
    assert!(manifest.contains("android.hardware.touchscreen"));
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (_lc, lkt, _lm) = generate(&lab).unwrap();
    assert!(lkt.contains("nativeSetRFormFactor") && lkt.contains("nativeSetRTracker"));
    assert!(lkt.contains("PASS tracker surface"));
}

#[test]
fn phase4_generics_result_modules_ime_security() {
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    assert!(lab.modules.iter().any(|m| m.contains("vendored=1")), "modules: {:?}", lab.modules);
    let (c, kt, manifest) = generate_dev(&lab, true).unwrap();
    // Specialize-first (0.28.4): Lab generics clone by default,
    // no dictionary fallback is used, so no box runtime ships.
    for needle in ["laghu_labIdentity_int", "laghu_labIdentity_str",
        "laghu_labIdentity_rec_labitem", "laghu_labSame_rec_labitem",
        "laghu_labDoubled_int",
        "LaghuResult laghu_labParseCount", "laghu_result_ok_int", "tag == 1",
        "labTriple", "vendorBase"] {
        assert!(c.contains(needle), "native missing {}", needle);
    }
    assert!(!c.contains("LaghuBox") && !c.contains("laghu_labIdentity_dict"),
        "fully specialized Lab must carry no dictionary runtime");
    for needle in ["imeInputTypes", "AUTOFILL_HINT_EMAIL_ADDRESS", "IME_ACTION_DONE",
        "getComposingSpanStart", "accessibilityLiveRegion", "customActions",
        "focusOrderNodes", "imeA11yVerdict", "securityVerdict", "usesCleartextTraffic=false"] {
        assert!(kt.contains(needle) || manifest.contains(needle), "host missing {}", needle);
    }
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    assert!(manifest.contains("android:usesCleartextTraffic=\"false\""));
    let report = security_report(&lab);
    assert!(report.contains("exportedCount=") && report.contains("cleartext=refused"), "{}", report);
    // Negatives: one designed code each, gallery fix entry.
    for (file, code) in [
        ("bad-generic-decl", "E3401"), ("bad-generic-op", "E3402"),
        ("bad-generic-infer", "E3403"), ("bad-result-when", "E3501"),
        ("bad-result-propagate", "E3502"), ("bad-result-state", "E3503"),
        ("bad-import-cycle", "E3701"), ("bad-module-private", "E3702"),
        ("bad-import-missing", "E3703"), ("bad-cleartext", "E3801"),
        ("bad-ime-arg", "E3901"), ("bad-a11y-action", "E3902"),
    ] {
        let path = format!("examples/{}.laghu", file);
        let diags = load_program_file(&path).err()
            .unwrap_or_else(|| panic!("{} should fail", file));
        assert!(diags.iter().any(|d| d.code == code),
            "{} expected {} got {:?}", file, code, diags.iter().map(|d| d.code).collect::<Vec<_>>());
        assert!(ERROR_CODE_FIXES.iter().any(|(c, _)| *c == code), "fix entry {}", code);
    }
    assert_eq!(ERROR_CODE_FIXES.len(), 101);
}


#[test]
fn phase4_consolidation_verdict_bindings_distinct() {
    // 0.24.0 item 1: every Lab verdict line binds its own field;
    // no verdict line binds rLayout/labLayout() (the intentional
    // Memory layout display is the only rLayout binding), and
    // plain String fields serialize escaped so multi-line layout
    // text cannot shift later verdict fields on restore.
    let lab_src = include_str!("../examples/lab.laghu");
    let mut verdict_fields: Vec<String> = Vec::new();
    for line in lab_src.lines() {
        let t = line.trim();
        if !t.starts_with("text(\"") { continue; }
        if let Some(start) = t.find("${state.r") {
            let rest = &t[start + 8..];
            if let Some(end) = rest.find('}') {
                let field = rest[..end].to_string();
                // Label before the binding, e.g. text("Gallery: ${...}")
                let label = t[6..start].trim_end_matches([':', ' ']).to_string();
                if field != "rLayout" {
                    // rMem* lines carry their label inside the
                    // verdict value itself (bare binding).
                    assert!(!label.is_empty() || field.starts_with("rMem"),
                        "unlabelled verdict line: {}", t);
                    verdict_fields.push(field);
                }
            }
        }
    }
    for own in ["rGallery", "rLibrary", "rTracker", "rGenericList", "rMap"] {
        assert!(verdict_fields.iter().any(|f| f == own),
            "verdict field {} has no display line", own);
    }
    // Exact own-field bindings for the device-found trio.
    for exact in ["text(\"Gallery: ${state.rGallery}\")",
                  "text(\"Library: ${state.rLibrary}\")",
                  "text(\"Tracker: ${state.rTracker}\")",
                  "text(\"Generic list: ${state.rGenericList}\")",
                  "text(\"Map: ${state.rMap}\")"] {
        assert!(lab_src.contains(exact), "missing exact binding {}", exact);
    }
    assert!(!lab_src.contains("Gallery: ${state.rLayout}"));
    assert!(!lab_src.contains("Library: ${state.rLayout}"));
    assert!(!lab_src.contains("Tracker: ${state.rLayout}"));
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (c, kt, _m) = generate(&lab).unwrap();
    for needle in ["nativeGetRGallery()", "nativeGetRLibrary()", "nativeGetRTracker()"] {
        assert!(kt.contains(needle), "host missing distinct getter {}", needle);
    }
    // Escaped plain-String serialize + unescape restore.
    assert!(c.contains("laghu_buf_append_escaped(&b, g_state.rGallery)"));
    assert!(c.contains("laghu_buf_append_escaped(&b, g_state.rLayout)"));
    assert!(c.contains("laghu_unescape_inplace(line); laghu_str_copy(g_state.rGallery"));
    // Report text carries the trio + new verdicts on own fields.
    for needle in ["gallery: ${state.rGallery}", "library: ${state.rLibrary}",
                   "tracker: ${state.rTracker}", "genericList: ${state.rGenericList}",
                   "map: ${state.rMap}"] {
        assert!(lab_src.contains(needle), "report missing {}", needle);
    }
}

#[test]
fn phase4_consolidation_ime_vendored_generic_list_map() {
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (c, kt, manifest) = generate(&lab).unwrap();
    // Item 2: declared IME/a11y counters nonzero without keyboard.
    for needle in ["declaredImeInputTypes = 1", "declaredAutofillHints = 1",
                   "declaredImeActions = 1", "declaredLiveRegions = 1",
                   "declaredCustomActions = 1", "declaredFocusOrderNodes = 2",
                   "declaredSource=laghu-declarations",
                   "composition=keyboard-dependent", "imeComposingEvents"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    // Item 3: vendored cap declared above current vendored size.
    assert_eq!(vendored_cap(&lab).map(|(cap, _, _)| cap), Some(1));
    assert_eq!(lab.vendored_bytes, 202);
    assert_eq!(vendored_verdict(&lab),
        "vendored: verdict=PASS vendoredBytes=202 vendoredCapKb=1 capBytes=1024");
    assert!(kt.contains("budgetVendoredCapKb = 1L"));
    // Item 4: generic List<T> clones + Map runtime/host surface.
    for needle in ["laghu_labListFirst_int(LaghuPVInt items)",
                   "laghu_labListFirst_str(LaghuPVStr items)",
                   "laghu_labListCount_int", "laghu_labListCount_str",
                   "LaghuPVMapEntry counts;", "LaghuPVMapEntry labels;",
                   "laghu_map_set_int(&state->counts",
                   "laghu_map_get_str(&state->labels",
                   "laghu_builtin_labMapVerdict",
                   "g_laghu_map_entry_live"] {
        assert!(c.contains(needle), "native missing {}", needle);
    }
    for needle in ["external fun nativeGetCounts(key: String): Long",
                   "external fun nativeGetCountsCount(): Int",
                   "external fun nativeGetLabels(key: String): String",
                   "external fun nativeGetLabelsCount(): Int"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    let layout = layout_report_text(&lab);
    assert!(layout.contains("Map<String,Int>") && layout.contains("hashed open-addressing"),
        "layout map line: {}", layout);
    // Negatives with gallery fix entries.
    for (file, code) in [
        ("bad-vendored-cap", "E2404"), ("bad-map-shape", "E3101"),
        ("bad-map-arg", "E3104"), ("bad-generic-list-dict", "E3402"),
    ] {
        let path = format!("examples/{}.laghu", file);
        let diags = load_program_file(&path).err()
            .unwrap_or_else(|| panic!("{} should fail", file));
        assert!(diags.iter().any(|d| d.code == code),
            "{} expected {} got {:?}", file, code,
            diags.iter().map(|d| d.code).collect::<Vec<_>>());
        assert!(ERROR_CODE_FIXES.iter().any(|(cd, _)| *cd == code), "fix entry {}", code);
    }
    // Colon budget form parses; weather fingerprint held.
    let colon = check_source(
        "state S { x: Int = 0 }\nbudget { vendoredCapKb: 4 }\nscreen Home(state: S) { column { text(\"x\") } }")
        .expect("colon budget form checks");
    assert_eq!(vendored_cap(&colon).map(|(cap, _, _)| cap), Some(4));
    let weather = check_source(include_str!("../examples/weather.laghu")).expect("weather checks");
    let (wc, _wkt, _wm) = generate(&weather).unwrap();
    assert!(wc.contains("DYN_STATE_SCHEMA \"laghustate1:9aaeda4f4e286ca0\""),
        "weather fingerprint must be held");
    assert!(!wc.contains("LaghuPVMapEntry"), "weather gains no map runtime");
}

#[test]
fn phase3_consolidation_soa_error_paths_cover() {
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (c, kt, manifest) = generate(&lab).unwrap();
    for needle in ["SoA stored layout: LaghuPVLabItem", "value[32]",
        "LaghuPVLabItem_scan_value", "laghu_builtin_labSoaStored",
        "soaStored layout=soa-columns", "serializeFormat=unchanged",
        "LaghuPVLabItem_node_copy", "memcpy(c, n, sizeof(LaghuPVLabItemNode))",
        "a->leaf.rows[i] == b->leaf.rows[i]) return 1",
        "coverDecodeFailures", "coverStats"] {
        assert!(c.contains(needle) || kt.contains(needle), "missing {}", needle);
    }
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    let layout = layout_report_text(&lab);
    assert!(layout.contains("storage=soa-columns"), "layout: {}", layout);
    let lib = check_source(include_str!("../examples/library.laghu")).expect("library checks");
    let (lc, lkt, _lm) = generate(&lib).unwrap();
    for needle in ["coverUri[32]", "revokedGrant=true", "atomicMissing=true",
        "coverPlaceholders", "nativeSetRCover"] {
        assert!(lc.contains(needle) || lkt.contains(needle), "library missing {}", needle);
    }
    assert!(include_str!("../examples/library.laghu").contains("emptySearch"));
    let tr = check_source(include_str!("../examples/tracker.laghu")).expect("tracker checks");
    let (_tc, tkt, _tm) = generate(&tr).unwrap();
    assert!(tkt.contains("nativeSetRTracker"), "reminder denied delivery fallback");
    assert!(include_str!("../examples/tracker.laghu").contains("emptyExport"));
    assert!(include_str!("../examples/tracker.laghu").contains("emptySearch"));
}

#[test]
fn depth_slice_generic_records_set_hashed_map() {
    // 0.27.0 depth slice, 0.28.4 win slice: specialize-first
    // record payloads, hashed Set, tuned hashed Map.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (c, kt, manifest) = generate(&lab).unwrap();
    for needle in ["laghu_labIdentity_rec_labitem",
                   "laghu_labSame_rec_labitem",
                   "laghu_labPick_rec_labitem(LabItem* value)",
                   "laghu_labListFirst_rec_labitem(LaghuPVLabItem items)",
                   "LaghuPVStr tags;", "LaghuPVInt numbers;",
                   "laghu_set_add_str(&state->tags",
                   "laghu_set_contains_int(&state->numbers",
                   "laghu_builtin_labSetVerdict",
                   "laghu_idx_lookup", "g_map_hash_probes", "g_set_hash_probes",
                   "laghu_hash_idx_clear_all", "alternatingBuilds=",
                   "contains=hashed-open-addressing-double-hashing",
                   "hashedEntries=10000", "get=hashed-open-addressing"] {
        assert!(c.contains(needle), "native missing {}", needle);
    }
    assert!(!c.contains("getScan=linear") && !c.contains("containsScan=linear"),
        "linear scan labels must be gone");
    for needle in ["external fun nativeGetTags(v: String): Boolean",
                   "external fun nativeGetTagsCount(): Int",
                   "external fun nativeGetNumbers(v: Long): Boolean"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    assert!(manifest.contains("versionCode=\"58\"")
        && manifest.contains("versionName=\"0.31.0\""));
    let layout = layout_report_text(&lab);
    assert!(layout.contains("Set<String>") && layout.contains("hashed open-addressing"),
        "layout depth lines: {}", layout);
    for (file, code) in [
        ("bad-set-shape", "E3101"), ("bad-set-arg", "E3104"),
        ("bad-set-method", "E3102"), ("bad-generic-set-dict", "E3402"),
    ] {
        let path = format!("examples/{}.laghu", file);
        let diags = load_program_file(&path).err()
            .unwrap_or_else(|| panic!("{} should fail", file));
        assert!(diags.iter().any(|d| d.code == code),
            "{} expected {} got {:?}", file, code,
            diags.iter().map(|d| d.code).collect::<Vec<_>>());
    }
    // Weather/hello gain no set/map runtime.
    let weather = check_source(include_str!("../examples/weather.laghu")).expect("weather checks");
    let (wc, _wkt, _wm) = generate(&weather).unwrap();
    assert!(!wc.contains("laghu_set_add") && !wc.contains("laghu_idx_lookup"));
    assert!(wc.contains("DYN_STATE_SCHEMA \"laghustate1:9aaeda4f4e286ca0\""));
}

#[test]
fn win_slice_specialize_first_dictionary_fallback() {
    // Concrete call sites specialize by default, including
    // arithmetic and List<T>, with no annotation and no box.
    let prog = check_source(
        "state S { scores: List<Int> = [] }\n\
             fun doubled<T>(value: T) -> T { return value + value }\n\
             fun firstOf<T>(items: List<T>) -> T { return items[0] }\n\
             fun useIt(inout state: S) -> Int { return doubled(21) + firstOf(state.scores) }\n\
             screen Home(state: S) { column { text(\"x\") } }")
        .expect("specialize-first program checks");
    let (c, _kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("laghu_doubled_int") && c.contains("laghu_firstOf_int"),
        "default clones missing");
    assert!(!c.contains("LaghuBox"), "no dictionary runtime when fully specialized");
    // Mixed instantiation: identity is called concretely and from
    // another generic (payload unknown there), so both the clone
    // and the labelled dictionary fallback are emitted.
    let mixed = check_source(
        "state S { n: Int = 0 }\n\
             fun identity<T>(value: T) -> T { return value }\n\
             fun wrap<T>(value: T) -> T { return identity(value) }\n\
             fun useIt(inout state: S) -> Int { return wrap(21) + identity(1) }\n\
             screen Home(state: S) { column { text(\"x\") } }")
        .expect("mixed program checks");
    let (mc, _mkt, _mm) = generate(&mixed).unwrap();
    for needle in ["laghu_identity_int", "laghu_identity_dict",
                   "laghu_wrap_int", "LaghuDict"] {
        assert!(mc.contains(needle), "mixed native missing {}", needle);
    }
    // @specialize refuses a call site with unknown payload.
    let bad = check_source(
        "state S { n: Int = 0 }\n\
             @specialize\n\
             fun pick<T>(value: T) -> T { return value }\n\
             fun wrap<T>(value: T) -> T { return pick(value) }\n\
             fun useIt(inout state: S) -> Int { return wrap(21) }\n\
             screen Home(state: S) { column { text(\"x\") } }");
    let diags = bad.err().expect("@specialize unknown site must fail");
    assert!(diags.iter().any(|d| d.code == "E3403"),
        "expected E3403 got {:?}", diags.iter().map(|d| d.code).collect::<Vec<_>>());
    // Set<Int>-only app: hashed set runtime without the String
    // persistent vector (kind gating), no map runtime.
    let set_only = check_source(
        "state S { numbers: Set<Int> = [] }\n\
             fun useIt(inout state: S) { state.numbers.add(3) }\n\
             screen Home(state: S) { column { text(\"x\") } }")
        .expect("set-only program checks");
    let (sc, _skt, _sm) = generate(&set_only).unwrap();
    assert!(sc.contains("laghu_set_add_int") && sc.contains("laghu_idx_lookup"));
    assert!(!sc.contains("laghu_set_contains_str") && !sc.contains("LaghuPVMapEntry"),
        "set-only app gains no string set or map runtime");
}

#[test]
fn phase5_gpu_renderer_crt_thermal() {
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (_c, kt, manifest) = generate(&lab).unwrap();
    for needle in ["LaghuGPU-GLES", "glDrawArrays", "textTexture", "RENDERMODE_WHEN_DIRTY",
                   "damage=full-redraw", "shaderFallback=simple-labelled", "crtFlags", "LaghuHwuiCanvasView",
                   "gpuVerdict", "thermal10s", "adapted=", "decision=GLES3",
                   "nativeSetRGpu", "nativeSetRThermal"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    let crt = check_source(include_str!("../examples/crt.laghu")).expect("crt checks");
    let (cc, ckt, _cm) = generate(&crt).unwrap();
    assert!(cc.contains("crt\\t%d"), "crt flags encoded: {}", &cc[..cc.len().min(200)]);
    // 0.25.4: bit weights must reach generated C exactly; the
    // double-ternary form made every toggle contribute 1.
    for needle in ["(g_state.scanlines) ? 1 : 0", "(g_state.aperture) ? 2 : 0",
                   "(g_state.vignette) ? 4 : 0", "(g_state.curvature) ? 8 : 0"] {
        assert!(cc.contains(needle), "crt bit weight missing {}: {}", needle, cc);
    }
    assert!(!cc.contains("? 1 : 0 ?"), "double-ternary crt flag bug must stay gone");
    assert!(ckt.contains("LaghuCanvasView(this"), "crt uses GPU canvas");
    // 0.25.2: curvature geometric (coeff 0.07) + bench auto-animates;
    // Lab (no crt()) must not auto-animate (idle verdicts).
    assert!(ckt.contains("0.07 * dot(p, p)"), "curvature barrel displacement");
    assert!(ckt.contains("d > 0.22"), "curvature darkening threshold");
    assert!(ckt.contains("private val crtAutoAnimate = true"), "crt auto-animate on");
    assert!(kt.contains("private val crtAutoAnimate = false"), "lab auto-animate off");
    assert!(ckt.contains("startCrtAnimation()"), "crt animation loop wired");
    // 0.25.2: no scissored partial redraw (double-buffer black),
    // float-only CRT flag math, labelled simple-shader fallback.
    // 0.30.0: glScissor exists only as the clipped parallax-layer
    // clip during a full redraw, disabled at endlayer — never as
    // a partial-redraw damage scissor.
    assert!(ckt.contains("Clipped parallax layer state (0.30.0 F1)"),
        "layer clip scissor labelled");
    assert!(ckt.contains("glDisable(android.opengl.GLES20.GL_SCISSOR_TEST)"),
        "layer clip scissor disabled at endlayer");
    assert!(!ckt.contains("int f = int(uCrt"), "no int flag math in shaders");
    assert!(ckt.contains("shaderFallback = linkProgram(svs, sfs)"),
        "shader fallback wired");
    // 0.25.4: shared uniform/varyings must declare matching
    // precision in both stages. Vertex default is highp, fragment
    // default here mediump; unqualified uCrt link-failed on Mali
    // (L0001 precision mismatch), so CRT toggles did nothing.
    for needle in ["uniform mediump float uCrt", "varying mediump vec4 vCol",
                   "varying mediump vec2 vUv"] {
        assert!(ckt.matches(needle).count() >= 2,
            "shared shader decl {} must appear in vertex+fragment", needle);
    }
    for bad in ["uniform float uCrt", "varying vec4 vCol", "varying vec2 vUv"] {
        assert!(!ckt.contains(bad), "unqualified shared shader decl must stay gone: {}", bad);
    }
    // Bad renderer is a designed diagnostic, not a C/Kotlin failure.
    let bad = check_source("state S { x: Int = 0 }\nscreen Home(state: S) { column { canvas(label = \"c\", renderer = \"vulkan\") { rect(x = 0, y = 0, w = 1, h = 1, color = \"red\") } } }");
    assert!(bad.is_err(), "bad renderer must fail check");
    let weather = check_source(include_str!("../examples/weather.laghu")).expect("weather checks");
    let (wc, _wkt, _wm) = generate(&weather).unwrap();
    assert!(wc.contains("DYN_STATE_SCHEMA \"laghustate1:9aaeda4f4e286ca0\""),
        "weather fingerprint must be held");
}

#[test]
fn task_runtime_calloc_and_nav_depth_guards() {
    let rt = include_str!("task_runtime.c");
    for needle in ["if (!c) return;", "if (!g) return NULL;", "if (!job) {",
                   "if (!g) return 1;",
                   "g_task_worker_create_failures",
                   "atomic_load(&g_task_workers_started) == 0",
                   "size > LAGHU_TASK_GROUP_MAX",
                   "LAGHU_CHANNEL_EFFECTIVE",
                   "group_index >= LAGHU_TASK_GROUP_MAX"] {
        assert!(rt.contains(needle), "task runtime guard missing: {}", needle);
    }
    assert!(!rt.contains("static int laghu_current_screen(void) {"));
    assert_eq!(rt.matches("g_nav[g_nav_depth - 1]").count(), 0);
    let emit = include_str!("emit_c.rs");
    assert!(emit.contains("static int laghu_current_screen(void)"));
    assert!(emit.contains("return laghu_current_screen(); }"));
    assert_eq!(env!("CARGO_PKG_VERSION"), "0.31.0");
}

#[test]
fn audit_truncation_sizing_and_malloc_guards() {
    // 0.28.4 audit: state String fields are compiler-sized from
    // assignments (rLayout holds the full labLayout() report, rMap /
    // rSet hold their verdict templates), over-cap copies are labelled
    // ...[truncated], ret/task buffers are sized for their payloads,
    // and node allocation is checked.
    let lab = load_program_file("examples/lab.laghu").map(|(_, p)| p).expect("lab checks");
    let (c, _kt, manifest) = generate(&lab).unwrap();
    assert!(manifest.contains("versionCode=\"58\"") && manifest.contains("versionName=\"0.31.0\""));
    for needle in ["laghu_str_copy", "...[truncated]", "laghu_trunc_mark",
                   "laghu_xmalloc", "laghu_xcalloc", "laghu_oom",
                   "char rLayout[32768]", "char rMap[4096]", "char rSet[2048]",
                   "laghu_ret_buf[131072]", "LAGHU_TASK_STRING_CAP 2048"] {
        assert!(c.contains(needle), "generated C missing {}", needle);
    }
    assert!(!c.contains("char rLayout[1024]"), "rLayout must not truncate labLayout()");
    assert!(!c.contains(")malloc("), "unchecked malloc must stay gone");
    assert_eq!(c.matches(")calloc(").count(), 3, "only task-runtime checked callocs remain");
    assert!(!c.contains("if (!n) return 0; int total"), "misleading indentation must stay gone");
}

#[test]
fn app_identity_package_version_and_manifest_fragments() {
    // 0.29.0 Phase 0.5 items 1-2: per-app package/version/label with
    // JNI names derived; defaults preserve prototype identity.
    let src = "app \"Laghu Clock\" package \"app.laghu.clock\" version \"0.1.0\" code 1\nstate S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"clock\") button(label = \"Go\") { state.n = state.n + 1 } } }";
    let prog = check_source(src).expect("clock identity checks");
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(manifest.contains("package=\"app.laghu.clock\""));
    assert!(manifest.contains("android:versionCode=\"1\""));
    assert!(manifest.contains("android:versionName=\"0.1.0\""));
    assert!(manifest.contains("android:label=\"Laghu Clock\""));
    assert!(kt.starts_with("// Generated by laghu."));
    assert!(kt.contains("\npackage app.laghu.clock\n"));
    assert!(!kt.contains("app.laghu.proto"));
    assert!(c.contains("Java_app_laghu_clock_MainActivity_nativeEvent0"));
    assert!(!c.contains("Java_app_laghu_proto_"));
    // Defaults unchanged.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (c2, kt2, m2) = generate(&plain).unwrap();
    assert!(m2.contains("package=\"app.laghu.proto\"") && m2.contains("versionName=\"0.31.0\""));
    assert!(kt2.contains("\npackage app.laghu.proto\n"));
    assert!(c2.contains("Java_app_laghu_proto_MainActivity_nativeSerialize"));
    // Invalid identity is E3904.
    for bad in [
        "app \"X\" package \"Clock\"\nstate S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }",
        "app \"X\" code 0\nstate S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }",
        "app \"X\"\napp \"Y\"\nstate S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }",
    ] {
        let diags = check_source(bad).err().expect("bad identity refused");
        assert!(diags.iter().any(|d| d.code == "E3904"), "{:?}", diags.iter().map(|d| d.code).collect::<Vec<_>>());
    }
    // Manifest fragments splice in the right places.
    let spliced = apply_manifest_fragments(&manifest,
        "    <uses-permission android:name=\"android.permission.VIBRATE\" />",
        "        <service android:name=\".ClockService\" android:exported=\"false\" />");
    let perm_at = spliced.find("VIBRATE").unwrap();
    let app_at = spliced.find("<application").unwrap();
    let svc_at = spliced.find("ClockService").unwrap();
    let close_at = spliced.find("</application>").unwrap();
    assert!(perm_at < app_at && svc_at < close_at);
    assert_eq!(apply_manifest_fragments(&manifest, "", ""), manifest);
}

#[test]
fn wall_clock_intrinsics_host_bridge_and_fallback() {
    let src = "app \"Clock\" package \"app.laghu.clock\" version \"0.1.0\" code 1\nstate S { n: Int = 0, status: String = \"\" }\nfun probe(inout state: S) { val e = localEpochMs(epochLocalDay(nowEpochMs()), 7, 30) state.n = epochLocalMinute(e) state.status = \"min ${state.n}\" }\nscreen Main(state: S) { column { text(state.status) button(label = \"Probe\") { probe(state) } } }";
    let prog = check_source(src).expect("time intrinsics check");
    let (c, kt, _m) = generate(&prog).unwrap();
    for needle in ["laghu_builtin_nowEpochMs", "laghu_builtin_localEpochMs",
                   "laghu_builtin_epochLocalDay", "laghu_builtin_epochLocalMinute",
                   "Java_app_laghu_clock_MainActivity_nativeInitTimeBridge",
                   "app/laghu/clock/LaghuTime"] {
        assert!(c.contains(needle), "generated C missing {}", needle);
    }
    for needle in ["object LaghuTime", "java.time.ZoneId.systemDefault()",
                   "transition.isGap", "nativeInitTimeBridge()"] {
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    // Apps not using them carry no bridge object or init call.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("LaghuTime") && !kt2.contains("nativeInitTimeBridge"));
}

#[test]
fn switch_node_and_inline_row_actions() {
    let src = "record Alarm { label: String = \"\", enabled: Bool = true }\nstate S { alarms: List<Alarm> = [], sel: Int = 0, vibrate: Bool = true, status: String = \"\" }\nfun toggle(inout state: S, idx: Int) { state.alarms[idx].enabled = state.alarms[idx].enabled == false }\nfun addMin(inout state: S, idx: Int) { state.status = \"plus ${idx}\" }\nscreen Main(state: S) { column { switch(label = \"Vibrate\", bind = state.vibrate) { state.vibrate = state.vibrate == false } list(state.alarms, height = 300, select = state.sel) { row { text(item.label) switch(label = \"Enabled\", bind = item.enabled) { toggle(state, itemIndex) } button(label = \"+1 min\") { addMin(state, itemIndex) } } } } }";
    let prog = check_source(src).expect("switch/row actions check");
    let (c, kt, _m) = generate(&prog).unwrap();
    for needle in ["nativeRowEvent0", "nativeRowEvent1", "itemIndex"] {
        assert!(c.contains(needle), "generated C missing {}", needle);
    }
    assert!(c.contains("switch:0:%d:Enabled") && c.contains("button:1:+1 min"));
    for needle in ["android.widget.Switch", "nativeRowEvent0(position)",
                   "nativeRowEvent1(position)", "onRowAction"] {
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    // Malformed row switch / unlabelled switch are designed errors.
    for bad in [
        "record A { n: Int = 0 }\nstate S { items: List<A> = [], sel: Int = 0 }\nscreen Main(state: S) { column { list(state.items, select = state.sel) { row { switch(label = \"On\", bind = item.n) { state.sel = itemIndex } } } } }",
        "state S { on: Bool = true }\nscreen Main(state: S) { column { switch(bind = state.on) { state.on = false } } }",
    ] {
        assert!(check_source(bad).is_err(), "bad switch accepted: {}", bad);
    }
}

#[test]
fn multiple_widgets_with_picker_labels() {
    let src = "app \"Laghu Clock\" package \"app.laghu.clock\" version \"0.1.0\" code 1\nstate S { next: String = \"7:00\" }\nwidget Digital label \"Laghu Clock\" { text(state.next) }\nwidget Analog label \"Laghu Clock Analog\" { text(state.next) text(\"analog\") }\nscreen Main(state: S) { column { text(state.next) } }";
    let prog = check_source(src).expect("two widgets check");
    let (_c, kt, m) = generate(&prog).unwrap();
    for needle in [".LaghuWidgetProvider\"", "android:label=\"Laghu Clock\"",
                   ".LaghuWidgetProvider2\"", "android:label=\"Laghu Clock Analog\"",
                   "@xml/laghu_widget_info", "@xml/laghu_widget2_info"] {
        assert!(m.contains(needle), "manifest missing {}", needle);
    }
    for needle in ["class LaghuWidgetProvider ", "class LaghuWidgetProvider2 ",
                   "fun widgetLines()", "fun widgetLines2()"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    let res = gen_resources(&prog);
    let paths: Vec<&str> = res.iter().map(|(p, _)| p.as_str()).collect();
    for needle in ["res/layout/laghu_widget.xml", "res/layout/laghu_widget2.xml",
                   "res/xml/laghu_widget_info.xml", "res/xml/laghu_widget2_info.xml"] {
        assert!(paths.contains(&needle), "resources missing {}", needle);
    }
    // Duplicate widget name is E2104; unlabelled widget falls back to app label.
    let dup = "state S { n: String = \"\" }\nwidget A { text(state.n) }\nwidget A { text(state.n) }\nscreen Main(state: S) { column { text(state.n) } }";
    assert!(check_source(dup).is_err());
}

#[test]
fn foreground_tick_declaration() {
    let src = "state S { n: Int = 0 }\nfun onTick(inout state: S) { state.n = state.n + 1 }\ntick every 1s { onTick(state) }\nscreen Main(state: S) { column { text(\"${state.n}\") } }";
    let prog = check_source(src).expect("tick checks");
    let (c, kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("nativeTick"));
    for needle in ["external fun nativeTick()", "startLaghuTick()", "stopLaghuTick()",
                   "postDelayed(laghuTickRunnable, 1000L)"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("LaghuTick") && !kt2.contains("nativeTick"));
    for bad in [
        "state S { n: Int = 0 }\ntick every 0s { state.n = 1 }\nscreen Main(state: S) { column { text(\"x\") } }",
        "state S { n: Int = 0 }\ntick every 1s { state.n = 1 }\ntick every 2s { state.n = 2 }\nscreen Main(state: S) { column { text(\"x\") } }",
        // Sub-second tick without a when-field, below the 100ms floor,
        // and naming a non-Bool field are all E3905.
        "state S { n: Int = 0 }\ntick every 100ms { state.n = 1 }\nscreen Main(state: S) { column { text(\"x\") } }",
        "state S { run: Bool = false }\ntick every 50ms when run { state.run = true }\nscreen Main(state: S) { column { text(\"x\") } }",
        "state S { n: Int = 0 }\ntick every 100ms when n { state.n = 1 }\nscreen Main(state: S) { column { text(\"x\") } }",
    ] { assert!(check_source(bad).is_err(), "bad tick accepted"); }
    // Conditional fast tick (Clock stopwatch tenths): 100ms only while
    // the named Bool field is true, 1s heartbeat otherwise.
    let fast = check_source("state S { run: Bool = false, n: Int = 0 }\nfun onTick(inout state: S) { state.n = state.n + 1 }\ntick every 100ms when run { onTick(state) }\nscreen Main(state: S) { column { text(\"${state.n}\") } }")
        .expect("conditional tick checks");
    let (_c3, kt3, _m3) = generate(&fast).unwrap();
    assert!(kt3.contains("if (nativeGetRun()) 100L else 1000L"),
        "conditional tick delay missing");
}

#[test]
fn canvas_logical_height_uniform_scale_and_diag_off() {
    // Clock 0.1.1 dial: canvas height=300 drew in a fixed 360x220
    // logical space stretched to the view — tall ellipse, clipped.
    // Declared height is the logical height; scale is uniform.
    let src = "state S { n: Int = 0 }\nscreen Main(state: S) { column { canvas(label = \"Dial\", height = 300) { circle(cx = 180, cy = 150, r = 110, color = \"#334155\", stroke = true) } text(\"${state.n}\") } }";
    let prog = check_source(src).expect("canvas checks");
    let (_c, kt, _m) = generate(&prog).unwrap();
    assert!(kt.contains("logicalHeight: Double = 220.0"), "logicalHeight param missing");
    assert!(kt.contains("budgetFrameAllocBytes, 300.0, false)"), "declared height not passed as logical height");
    assert!(kt.contains("else minOf(surfW / 360.0, surfH / logicalHeight)"), "GPU uniform scale missing");
    assert!(kt.contains("else minOf(width / 360.0, height / logicalHeight)"), "HWUI uniform scale missing");
    assert!(!kt.contains("y / 220.0"), "fixed 220 logical height remains");
    // Text updater invalidates fully: no ghost glyphs under partial damage.
    assert!(kt.contains(".invalidate(); viewUpdates++"), "text invalidate missing");
    // LAGHU_DIAGNOSTICS=off hides diag surface for user builds.
    std::env::set_var("LAGHU_DIAGNOSTICS", "off");
    let (_c2, kt2, _m2) = generate(&prog).unwrap();
    std::env::remove_var("LAGHU_DIAGNOSTICS");
    assert!(kt2.contains("diag.visibility = android.view.View.GONE"), "diag line not hidden");
    assert!(kt2.contains("toggle.visibility = android.view.View.GONE"), "diag toggle not hidden");
}

#[test]
fn ghost_repaint_and_app_facade_host() {
    // Clock stopwatch ghost (0.1.2 device video): the GL canvas
    // recycled published Cmd objects into a pool and mutated them
    // on the UI thread while the GL thread could still be drawing
    // a list containing them — torn frames. Published display
    // lists are immutable snapshots now; the HWUI canvas (UI
    // thread only) keeps its pool. The 100ms tick also persisted
    // state ten times a second on the main thread (tenths skipped
    // under jank); tick refreshes every time, persists at most 1/s.
    // Material text carries the opaque surface colour so partial
    // damage repaint clears old glyphs.
    let src = "app \"Ghost\" package \"app.example.ghost\" version \"0.1.0\" code 1\ntheme = \"material\"\nfacade fun clockSync() -> String into rSync effects [io]\nstate S { run: Bool = false, n: Int = 0, rSync: String = \"\" }\nfun onTick(inout state: S) { state.n = state.n + 1 clockSync() }\ntick every 100ms when run { onTick(state) }\nscreen Main(state: S) { column { text(\"${state.n}\") canvas(label = \"Dial\", height = 300) { line(x1 = 180, y1 = 150, x2 = state.n, y2 = 40, color = \"red\", width = 4) } } }";
    let prog = check_source(src).expect("ghost host checks");
    let (_c, kt, _m) = generate(&prog).unwrap();
    let gl = kt.split("class LaghuHwuiCanvasView").next().unwrap();
    assert!(!gl.contains("cmdPool"), "GL canvas must not pool published commands");
    assert!(gl.contains("immutable snapshots"), "GL snapshot rationale missing");
    assert!(kt.contains("nativeTick(); afterTick()"), "tick must use persist-throttled path");
    assert!(kt.contains("private fun afterTick()"), "afterTick missing");
    assert!(kt.contains("setBackgroundColor(0xFFFFFBFE.toInt())"), "material text opaque surface missing");
    // App facade delegation: unknown facade -> LaghuAppFacade glue,
    // labelled stub when absent; state persisted before drain.
    assert!(kt.contains("LaghuAppFacade"), "app facade delegation missing");
    assert!(kt.contains("stub-not-implemented (no LaghuAppFacade.clockSync in app glue)"),
        "labelled app-facade stub missing");
    assert!(kt.contains("Persist before draining facade requests"),
        "persist-before-drain missing");
}

#[test]
fn record_ctor_named_args_bind_by_name() {
    // Regression: Alarm(id = 1, hour = 7) once generated the hour
    // value in the label (String) slot via positional fallback.
    let src = "record Alarm { id: Int = 0, label: String = \"\", hour: Int = 7, enabled: Bool = true }\nstate S { alarms: List<Alarm> = [], status: String = \"\" }\nfun add(inout state: S) { state.alarms.append(Alarm(id = 1, hour = 9)) }\nscreen Main(state: S) { column { text(state.status) button(label = \"Add\") { add(state) } } }";
    let prog = check_source(src).expect("ctor checks");
    let (c, _kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("laghu_rec_alarm_new(1, \"\", 9, 1)"), "ctor misaligned");
}

#[test]
fn wide_record_restore_and_plain_list_adapter() {
    // Clock-found: 19-field record restore overflowed laghu_f[16];
    // plain list adapter trailing lambda bound to onRowAction.
    let mut fields = String::new();
    for i in 0..19 { fields.push_str(&format!("f{}: Int = {}, ", i, i)); }
    let src = format!("record Wide {{ {} }}\nstate S {{ items: List<Wide> = [], sel: Int = 0, status: String = \"\" }}\nscreen Main(state: S) {{ column {{ list(state.items, select = state.sel) {{ row {{ text(\"${{item.f0}}\") }} }} }} }}", fields);
    let prog = check_source(&src).expect("wide record checks");
    let (c, kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("char* laghu_f[19]"), "restore field array not sized to record");
    assert!(kt.contains("onBind = { ns, recycled"), "plain adapter must name onBind");
}

#[test]
fn template_strings_materialize_in_record_contexts() {
    // Clock 0.1.0 device defect: timer rows showed only "running="
    // because template strings assigned to a list-element record
    // field (and passed as constructor arguments, laps) were
    // stripped to their literal parts by expr(). Every expression
    // context must materialize ${...} via laghu_tpl.
    let src = "record Item { label: String = \"\", n: Int = 0, running: Bool = false, summary: String = \"\" }\nstate S { items: List<Item> = [], sel: Int = 0, status: String = \"\" }\nfun refresh(inout state: S) { var i = 0 while (i < state.items.count) { state.items[i].summary = \"${state.items[i].label}  n=${state.items[i].n}  running=${state.items[i].running}\" i = i + 1 } state.items.append(Item(label = \"Lap\", n = 3, summary = \"Lap ${state.items.count} total\")) }\nscreen Main(state: S) { column { text(state.status) list(state.items, select = state.sel) { row { text(item.summary) } } button(label = \"Go\") { refresh(state) } } }";
    let prog = check_source(src).expect("template record checks");
    let (c, _kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("laghu_tpl(\"%s  n=%lld  running=%lld\""),
        "record-field template not materialized");
    assert!(c.contains("laghu_tpl(\"Lap %lld total\""),
        "constructor-arg template not materialized");
    assert!(!c.contains("laghu_str_new(\"    running=\")"),
        "stripped literal summary still generated");
    assert!(c.contains("static const char* laghu_tpl(const char* fmt, ...)"),
        "laghu_tpl runtime helper missing");
}

#[test]
fn extframe_slider_and_extstats_facade() {
    // Seam 0.1: extFrame canvas command, slider element, extStats
    // facade, F64 setter, per-app identity on the bench shape.
    let src = "app \"ExtFrame Bench\" package \"app.laghu.extframe\" version \"0.1.0\" code 1\nfacade fun extStats() -> String into status effects []\nstate S { producer: Int = 1, crop: F64 = 0, scan: F64 = 0, curv: F64 = 0, vig: F64 = 0, continuous: Bool = false, status: String = \"\" }\nscreen Main(state: S) { column { canvas(label = \"Aperture\", height = 270) { extFrame(slot = 0, producer = state.producer, x = 0, y = 0, w = 360, h = 270, frameW = 640, frameH = 480, crop = state.crop, scanlines = state.scan, curvature = state.curv, vignette = state.vig, continuous = state.continuous) } slider(label = \"Scanlines\", bind = state.scan, min = 0, max = 1) button(label = \"Read stats\") { extStats() } text(state.status) } }";
    let prog = check_source(src).expect("extframe bench shape checks");
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(manifest.contains("package=\"app.laghu.extframe\""));
    assert!(manifest.contains("android:versionCode=\"1\""));
    assert!(manifest.contains("android:versionName=\"0.1.0\""));
    for needle in ["extframe\\t%g\\t%g\\t%g\\t%g\\t%g\\t%g\\t%g\\t%g\\t%g\\t%g\\t%g\\t%g\\t%d\\n",
                   "nativeSetScan", "jdouble v"] {
        assert!(c.contains(needle), "generated C missing {}", needle);
    }
    for needle in ["interface LaghuExtFrameProducer", "object LaghuExtFrames",
                   "samplerExternalOES", "GL_OES_EGL_image_external",
                   "0x8D65", "SurfaceTexture", "setDefaultBufferSize",
                   "setOnFrameAvailableListener", "updateTexImage",
                   "getTransformMatrix", "RENDERMODE_CONTINUOUSLY",
                   "extFrames=", "extTimestampNs=", "drawMsP95=",
                   "aperturePx=", "minimalCrt=", "extGlue=",
                   "android.widget.SeekBar", "nativeSetScan(",
                   "return LaghuExtFrames.stats()",
                   "surfaceDestroyed",
                   "preserveEGLContextOnPause = true",
                   "setupExtGl(deleteOldGl = true)"] {
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    // Background/return regression (device FAIL on bench 0.1.0):
    // preserveEGLContextOnPause means onSurfaceCreated may not fire
    // on resume, while surfaceDestroyed already released the ext
    // surface. Recovery must therefore run from the draw and
    // surface-changed paths, not only from onSurfaceCreated:
    // definition + both call sites.
    assert!(kt.matches("extRecoverIfNeeded()").count() >= 3,
        "ext recovery must be defined and called from draw + changed");
    // Producer-switch regression (device FAIL on bench 0.1.1):
    // a Canvas producer's lockCanvas connects the BufferQueue as
    // NATIVE_WINDOW_API_CPU and nothing disconnects it while the
    // Surface lives, so a MediaCodec producer handed the SAME
    // Surface cannot connect as NATIVE_WINDOW_API_MEDIA
    // (already-connected, -22) and queues no frames: aperture
    // black, extHasFrame=false, until surface recreation on
    // background/return masked it. A kind/slot switch must
    // therefore recreate the SurfaceTexture+Surface (fresh
    // BufferQueue) on the GL thread before attaching the new
    // producer, never attach a different producer to the old
    // Surface. Definition + draw-path call site:
    assert!(kt.matches("extRecreateIfProducerChanged()").count() >= 2,
        "producer switch must recreate ext surface from draw path");
    assert!(kt.contains("extProducerSurfaceStale"),
        "producer switch must mark the old surface stale, not reuse it");
    // Missing aperture geometry is E1304; unlabelled slider E1001.
    let bad = "state S { producer: Int = 1 }\nscreen Main(state: S) { column { canvas(label = \"x\") { extFrame(producer = state.producer, x = 0, y = 0) } } }";
    assert!(codes(bad).contains(&"E1304"), "{:?}", codes(bad));
    let bad_slider = "state S { scan: F64 = 0 }\nscreen Main(state: S) { column { slider(bind = state.scan) } }";
    assert!(codes(bad_slider).contains(&"E1001"), "{:?}", codes(bad_slider));
    // Apps without canvas/extStats carry no ext surface.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("LaghuExtFrames") && !kt2.contains("SeekBar"));
}

#[test]
fn facade_glue_dispatch_for_unknown_names() {
    // Seam 0.2 (A), on the LaghuAppFacade convention landed on
    // main (210724e): a facade name the host template does not
    // implement delegates reflectively to a typed method on an
    // object named LaghuAppFacade in the app package,
    // fun <name>(context: Context, ...): <ret>; numeric results
    // convert through Number, absent glue / missing method /
    // exception keeps the labelled PARTIAL stub, never a crash
    // or a fake pass. Known template names (extStats here) stay
    // on their template implementation. F64 facade returns are
    // declarable (E2301 allowance) and route the same way.
    let src = "app \"Media Bench\" package \"app.example.media\" version \"0.2.0\" code 4\nfacade fun extStats() -> String into status effects []\nfacade fun mediaCmd(cmd: String) -> String into mediaStatus effects [io]\nfacade fun mediaPosition() -> Int into resumeMs effects []\nfacade fun mediaPlaying() -> Bool into playing effects []\nfacade fun mediaRate() -> F64 into rate effects []\nstate S { status: String = \"\", mediaStatus: String = \"\", resumeMs: Int = 0, playing: Bool = false, rate: F64 = 0 }\nscreen Main(state: S) { column { button(label = \"Play\") { mediaCmd(\"play\") } button(label = \"Poll\") { mediaPosition() } text(state.mediaStatus) } }";
    let prog = check_source(src).expect("media facade shape checks");
    let (_c, kt, _m) = generate(&prog).unwrap();
    for needle in ["LaghuAppFacade",
                   "appFacade(context, \"mediaCmd\", arrayOf(cmd), arrayOf(String::class.java))",
                   "appFacade(context, \"mediaPosition\", arrayOf(), arrayOf())",
                   "appFacade(context, \"mediaPlaying\"",
                   "appFacade(context, \"mediaRate\"",
                   "(appResult as? Number)?.toLong()",
                   "(appResult as? Number)?.toDouble()",
                   "(appResult as? Boolean)",
                   "PARTIAL facade mediaCmd stub-not-implemented (no LaghuAppFacade.mediaCmd in app glue)",
                   "Persist before draining facade requests",
                   "return LaghuExtFrames.stats()"] {
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    // No second, competing glue convention is emitted.
    assert!(!kt.contains("LaghuFacadeHandler") && !kt.contains("\".FacadeGlue\""),
        "competing FacadeGlue convention must not be emitted");
    // Apps with no facade declaration carry no glue surface.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("\".LaghuAppFacade\"") && !kt2.contains("appFacade(context,"));
}

#[test]
fn extframe_play_carries_laghu_resume_ms() {
    // Seam 0.2 background-resume regression (device FAIL on bench
    // 0.2.0, 2026-12-20): pattern->Media3 re-attach applied
    // resumeMs=2505 and in-app pause/play was exact, but PLAY
    // after background return reloaded at posMs=0. Cause: Laghu
    // playMedia sent a bare "play" (resumeMs never reached the
    // glue on that path), and the glue play handler restarted on
    // its reload paths (ENDED seekTo(0), error prepare()) with
    // no Laghu position to seek to. PLAY must therefore carry
    // Laghu's resumeMs (play|<resumeMs>) and every glue reload
    // path must seek/re-prepare at it; a bare seekTo(0) restart
    // must not come back.
    let bench = include_str!("../examples/extframe/extframe.laghu");
    assert!(check_source(bench).is_ok(), "extframe bench checks");
    assert!(bench.contains("mediaCmd(\"play|${state.resumeMs}\")"),
        "Laghu PLAY must carry resumeMs to the glue");
    assert!(!bench.contains("mediaCmd(\"play\")"),
        "bare play drops Laghu's resumeMs");
    let glue = include_str!("../examples/extframe/android/ExtFrameGlue.kt");
    assert!(!glue.contains("seekTo(0)"),
        "glue PLAY must not restart at 0 on the ENDED path");
    for needle in ["val resumeMs = (parts.getOrNull(1)",
                   "p.seekTo(resumeMs)",
                   "MediaItem.fromUri(currentUri), resumeMs"] {
        assert!(glue.contains(needle), "glue play-resume missing {}", needle);
    }
}

#[test]
fn channel3l_surf_away_captures_live_position() {
    // Bundle 1.1 device FAIL (Robert, 2026-12-20): surf away from
    // a playlist channel and back resumed a few seconds EARLY.
    // Cause: tune() saved state.resumeMs, which only syncs on
    // Poll/Pause facade delivery — stale by the time since the
    // last poll. Facade results drain after the handler (no
    // synchronous return, labelled ceiling), so leaving must
    // capture the live position into a dedicated field at
    // leave-time (queued before any pause/load command) and the
    // next event must commit it to the left channel before any
    // tune back reads that channel's resumeMs.
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(check_source(app).is_ok(), "channel3l checks");
    assert!(app.contains("facade fun mediaPosition() -> Int into capturedMs"),
        "live position must land in a dedicated capturedMs field, not resumeMs");
    assert!(app.contains("fun captureResume(inout state: ShellState)"),
        "leaving paths must capture the live position");
    assert!(app.contains("fun commitPendingResume(inout state: ShellState)"),
        "next event must commit the captured position to the left channel");
    // tune: commit first (surf-back reads fresh resume), then
    // capture the item being left — never save stale resumeMs.
    let tune = app.split("fun tune(inout state: ShellState, channel: Int) {").nth(1).unwrap();
    let commit_at = tune.find("commitPendingResume(state)").expect("tune commits pending");
    let capture_at = tune.find("captureResume(state)").expect("tune captures leaving");
    assert!(commit_at < capture_at, "tune must commit before capturing");
    assert!(!app.contains("syncResume(state)"),
        "stale syncResume save must not come back");
}

#[test]
fn channel3l_restore_derives_item_from_playlist() {
    // Bundle 1.2a device FAIL (Robert, 2026-12-20): after
    // shuffle NEXT + swipe-away restart, restore opened the
    // OTHER playlist video at the expected resume time.
    // Cause: restoreProducer trusted the persisted currentUri
    // snapshot, which can diverge from playlists[p].itemIndex
    // (the readout/bag truth) — e.g. shuffle toggle resetLap
    // moves itemIndex without loading, and the pending-resume
    // capture was transient, so pause-then-process-death lost
    // the commit entirely. Restore must derive the item from
    // the playlist (channel + itemIndex), reconcile
    // currentUri/title, and the pending capture must persist
    // so togglePower can commit it after death.
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(check_source(app).is_ok(), "channel3l checks");
    let restore = app.split("fun restoreProducer(inout state: ShellState) {")
        .nth(1).unwrap().split("fun togglePower").next().unwrap();
    assert!(restore.contains("commitPendingResume(state)"),
        "restore must commit a persisted pending capture first");
    assert!(restore.contains("itemAt(state, state.currentChannel, state.playlists[p].itemIndex)"),
        "restore must derive the item from playlist itemIndex, not the currentUri snapshot");
    for field in ["capturedMs: Int", "pendingChannel: Int",
                  "pendingUri: String", "pendingItemIndex: Int"] {
        assert!(app.contains(field), "pending capture field {} present", field);
        assert!(!app.contains(&format!("transient {}", field)),
            "pending capture field {} must persist across process death", field);
    }
}

#[test]
fn channel3l_resume_never_zeroed_by_stale_capture() {
    // 1.2a device FAIL (Robert, 2026-12-20, 0.3.2 repeat):
    // same video restored but started at the beginning.
    // A zero/stale pending capture must never overwrite a
    // committed resume, restore must take the later of
    // state/playlist/catalogue positions, play must reconcile
    // playlist resume before play|<resumeMs>, and glue load
    // with startMs>0 must force setMediaItem(uri, startMs)
    // rather than same-item keep-position.
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    let commit = app.split("fun commitPendingResume(inout state: ShellState) {")
        .nth(1).unwrap().split("fun loadVideo").next().unwrap();
    assert!(commit.contains("state.capturedMs > 0"),
        "zero/stale capture must not zero a committed resume");
    let restore = app.split("fun restoreProducer(inout state: ShellState) {")
        .nth(1).unwrap().split("fun togglePower").next().unwrap();
    assert!(restore.contains("state.catalogue[i].resumeMs > state.resumeMs"),
        "restore resume is later of state/playlist/catalogue");
    let glue = include_str!("../examples/channel3l/android/ExtFrameGlue.kt");
    assert!(glue.contains("startMs > 0"),
        "glue load with startMs>0 forces setMediaItem at startMs");
}

#[test]
fn channel3l_pause_capture_commits_without_poll() {
    // 1.2a device FAIL (Robert, 2026-12-20, 0.3.3): restart
    // resume passed ONLY if Poll media was pressed before
    // closing. Poll commits the pause capture into resumeMs
    // in-process; without it, resume depended on a pending
    // capture surviving swipe-kill, and backgrounding while
    // playing captured nothing at all (host onPause only
    // persisted state; live position stayed in the player).
    // Fix: generic `fun onPause(inout state: S)` hook — host
    // Activity.onPause calls it, drains the facade queue
    // (capture result lands + persists), calls it again so
    // the app commits the fresh capture, drains, then final
    // persist. Pause/background then swipe-kill restores
    // resume with no poll.
    let src = "app \"Shell\" package \"app.example.shell\" version \"0.1.0\" code 1\nstate S { n: Int = 0 }\nfun onPause(inout state: S) { state.n = state.n + 1 }\nscreen Main(state: S) { column { text(\"x\") } }";
    let prog = check_source(src).expect("onPause shape checks");
    let (c, kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("nativeOnPause"),
        "generated C must expose nativeOnPause");
    // Host onPause sequence: handler, drain, handler, drain,
    // before the final persist — capture commits pre-death.
    let pause = kt.split("override fun onPause() {").nth(1).unwrap()
        .split("private var lastPersistMs").next().unwrap();
    let first = pause.find("nativeOnPause()").expect("onPause calls handler");
    let drain = pause[first..].find("drainPending()").expect("onPause drains facade queue") + first;
    let second = pause[drain..].find("nativeOnPause()").expect("onPause calls handler again to commit") + drain;
    assert!(first < drain && drain < second,
        "onPause must capture, drain, then commit");
    // Plain app: no onPause surface.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("nativeOnPause"),
        "plain host must not carry onPause surface");
    // Wrong shape is E3907, never a silent no-op.
    let bad = "state S { n: Int = 0 }\nfun onPause(x: Int) { }\nscreen Main(state: S) { column { text(\"x\") } }";
    assert!(codes(bad).contains(&"E3907"), "{:?}", codes(bad));
    // App: onPause captures fresh then commits on second call.
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(check_source(app).is_ok(), "channel3l checks");
    let hook = app.split("fun onPause(inout state: ShellState) {")
        .nth(1).expect("channel3l declares onPause")
        .split("fun onBack").next().unwrap();
    assert!(hook.contains("captureResume(state)"),
        "onPause must capture live position without poll");
    assert!(hook.contains("commitPendingResume(state)"),
        "onPause second call must commit the drained capture");
}

#[test]
fn orientation_decl_locks_landscape_and_canvas_fits() {
    // 1.2a device defect (Robert, 2026-12-20, 0.3.4 recording):
    // landscape aperture tiny/cropped top-centre, readout pushed
    // off. Ruling: final app landscape only like original
    // Channel 3; portrait is not a supported layout.
    let src = "app \"Shell\" package \"app.example.shell\" version \"0.1.0\" code 1\norientation \"sensorLandscape\"\nstate S { n: Int = 0 }\nscreen Main(state: S) { column { canvas(label = \"tube\", height = 270) { } } }";
    let prog = check_source(src).expect("orientation decl checks");
    let (_c, kt, m) = generate(&prog).unwrap();
    assert!(m.contains("android:screenOrientation=\"sensorLandscape\""),
        "manifest must lock sensorLandscape: {}", m);
    // Canvas view height grows in landscape so the exact 4:3
    // aperture fills the short axis instead of letterboxing tiny.
    assert!(kt.contains("screenWidthDp > resources.configuration.screenHeightDp"),
        "canvas height must adapt in landscape");
    assert!(kt.contains("canvasHdp"),
        "canvas layout height must use the landscape-fit height");
    // Plain app: no orientation lock.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, _kt2, m2) = generate(&plain).unwrap();
    assert!(!m2.contains("screenOrientation"),
        "plain manifest must not lock orientation");
    // Unknown orientation value is refused, never silently ignored.
    let bad = "orientation \"sideways\"\nstate S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }";
    assert!(!codes(bad).is_empty(), "bad orientation must be diagnosed");
    // App declares the lock and ships 0.4.3/code13.
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(app.contains("orientation \"sensorLandscape\""),
        "channel3l must declare sensorLandscape");
    assert!(app.contains("version \"0.6.0\" code 15"),
        "channel3l must be 0.6.0/code15");
    assert!(check_source(app).is_ok(), "channel3l checks");
}

#[test]
fn canvas_image_and_pad_overlay_surface() {
    // 1.2b visual: plate image inside canvas + pad overlaid on tube.
    let src = "state S { batch: String = \"\" }\nscreen Main(state: S) { column { canvas(label = \"room\", height = 203) { image(asset = \"bedroom-plate.webp\", x = 0, y = 0, w = 360, h = 203) } pad(label = \"tube\", height = 203, overlay = true, bind = state.batch) { } } }";
    let prog = check_source(src).expect("image+overlay checks");
    let (c, kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("image\\t"), "canvas commands must encode image: {}", c);
    assert!(kt.contains("LaghuPadView") && kt.contains("topMargin"), "overlay pad must overlap canvas");
    assert!(kt.contains("bedroom-plate") || kt.contains("image"), "host must draw asset image");
    // 0.4.0 device FAIL: textured quad used the text-atlas alpha
    // path (vCol.rgb, alpha from texture), so the plate's RGB
    // never reached the screen. Image mode (uUseTex=2) must
    // sample texture RGB; text mode (1) keeps the alpha mask.
    assert!(kt.contains("uUseTex > 1.5") && kt.contains("t.rgb"),
        "image quad must sample texture RGB, not text alpha mask");
    assert!(kt.contains("flush(2, texId)"), "image draw must use RGB texture mode");
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(app.contains("bedroom-plate.webp") && app.contains("basement-den-plate.webp"), "both plates");
    assert!(!app.contains("pad(label"), "0.6.0 rollback: no pad, host plate gestures direct");
    // Fullscreen cover crop like original (edges/floor crop,
    // cabinet visible), derived
    // plate/aperture geometry transient with whole-room defaults
    // so restored pre-1.2b aperture (300x225) cannot cover plate.
    assert!(app.contains("cover = true"), "fullscreen cover crop");
    assert!(app.contains("transient apertureX: Int = 113"), "aperture derived/transient");
    assert!(app.contains("version \"0.6.0\" code 15"), "channel3l 0.6.0/code15");
    assert!(check_source(app).is_ok(), "channel3l checks");
}

#[test]
fn fullscreen_decl_and_room_hotspots() {
    // 0.4.1 device: plate renders but homepage is not fullscreen
    // (header, white margins, dev stuff below scrollable) and
    // room hotspots (cases/console) do nothing.
    let src = "app \"Room\" package \"app.example.room\" version \"0.1.0\" code 1\norientation \"sensorLandscape\"\nfullscreen true\nstate S { batch: String = \"\" }\nscreen Main(state: S) { column { canvas(label = \"room\", height = 203, cover = true) { } pad(label = \"room\", height = 203, overlay = true, bind = state.batch) { } } }";
    let prog = check_source(src).expect("fullscreen decl checks");
    let (_c, kt, _m) = generate(&prog).unwrap();
    assert!(kt.contains("laghuFullscreen = true"), "host must know fullscreen");
    assert!(kt.contains("WindowInsetsController") || kt.contains("SYSTEM_UI_FLAG"), "immersive bars hidden");
    assert!(kt.contains("endXMilli="), "pad header must carry tap position");
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("laghuFullscreen = true"), "plain app not fullscreen");
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(app.contains("fullscreen true"), "channel3l fullscreen");
    assert!(app.contains("version \"0.6.0\" code 15"), "channel3l 0.6.0/code15");
    assert!(app.contains("screen Home("), "homepage screen");
    assert!(app.contains("fun uiDispatch"), "hybrid dispatch replaces hotspotTap");
    assert!(check_source(app).is_ok(), "channel3l checks");
}

#[test]
fn channel3l_043_osd_off_snow_warp_and_library_crash() {
    // 0.4.2 device: green CH shows before power; snow is binary
    // 160x120 noise, curvature spherical barrel; tapping cases
    // crashed in ViewGroup.hasChildWithZ (null child) during
    // traversal after screen-change teardown (bugreport
    // 2026-12-20 23:43:47, app.channel3l).
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(app.contains("version \"0.6.0\" code 15"), "channel3l 0.6.0/code15");
    assert!(app.contains("channelTenthsMigrated"), "0.6.0 tenths migration flag");
    assert!(app.contains("fun migrateChannels"), "0.5.0 state migrates x10 once");
    let glue = include_str!("../examples/channel3l/android/ExtFrameGlue.kt");
    assert!(glue.contains("val nw = 320"), "era snow 320 wide");
    assert!(glue.contains("val nh = 240"), "era snow 240 high");
    assert!(glue.contains("0.62"), "original snow gain 0.62");
    assert!(glue.contains("roll"), "original rolling bar");
    let prog = check_source(app).expect("channel3l checks");
    let (_c, kt, _m) = generate(&prog).unwrap();
    assert!(kt.contains("0.26"), "cylindrical ax coefficient");
    assert!(kt.contains("0.20"), "cylindrical ay coefficient");
    assert!(kt.contains("adapter = null"), "detach list adapters before teardown");
    assert!(kt.contains("screenRebuildPending"), "screen rebuild deferred one frame");
}


#[test]
fn hostui_hybrid_overlay_surface() {
    // Hybrid switch (Robert 2026-12-21): Laghu UI screens
    // retired; original Channel 3 UI ported into host glue
    // overlay, Laghu remains brain via uicmd batches + ui|
    // snapshots. Fail-side: hostui was E1304 pre-fix.
    let src = "state S { batch: String = \"\" }\nscreen Main(state: S) { column { canvas(label = \"room\", height = 203) { } hostui(label = \"panels\", bind = state.batch) { } } }";
    let prog = check_source(src).expect("hostui checks");
    let (_c, kt, _m) = generate(&prog).unwrap();
    assert!(kt.contains("HostUiView"), "host must instantiate glue overlay");
    assert!(kt.contains("topMargin"), "hostui overlays canvas");
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("HostUiView"), "plain app no hostui surface");
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(app.contains("hostui(label"), "channel3l hybrid overlay");
    assert!(!app.contains("screen Library("), "Laghu library screen retired");
    assert!(!app.contains("screen Settings("), "Laghu settings screen retired");
    assert!(app.contains("fun uiDispatch"), "Laghu brain dispatch");
    assert!(app.contains("fun pushUi"), "Laghu snapshot push");
    let ui = include_str!("../examples/channel3l/android/HostUiView.kt");
    assert!(ui.contains("Diagnostics / Developer"), "dev section in settings");
    assert!(ui.contains("33.1"), "decimal subchannels");
    assert!(ui.contains("deferredTeardown"), "teardown deferred out of touch dispatch");
    assert!(ui.contains("GAMES FOLDER"), "library rail direct port");
    let osd = include_str!("../examples/channel3l/android/OsdPort.kt");
    assert!(osd.contains("BarGraph") && osd.contains("selectedRow"), "Osd direct port");
    let touch = include_str!("../examples/channel3l/android/TouchControlsPort.kt");
    assert!(touch.contains("controlsActive"), "controls only in game rule");
    assert!(touch.contains("REGION_CABINET_SIDE"), "cabinet-side swipe only");
    assert!(ui.contains("Controls only in game") || ui.contains("only in game"), "game controls rule");
    assert!(check_source(app).is_ok(), "channel3l checks");
}

#[test]
fn field_text_dialog_transport() {
    // 0.6.0 hybrid: host dialog text rides uicmd batches as
    // percent-encoded text=<pct>; fieldText decodes it.
    let src = "state S { batch: String = \"\" }\nfun onPad(inout state: S) { var t = fieldText(state.batch, \"text\") }\nscreen Main(state: S) { column { text(\"x\") } }";
    let prog = check_source(src).expect("fieldText checks");
    let (c, _kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("fieldText"), "C builtin emitted");
    let app = include_str!("../examples/channel3l/channel3l.laghu");
    assert!(app.contains("fieldText(state.batch"), "brain reads dialog text");
}

#[test]
fn pinned_app_deps_txt_validation() {
    // Seam 0.2 (B): android/deps.txt pins app dependencies, one
    // per line, geckoview-deps.txt format. Valid file validates
    // and counts; every malformed shape is E3906 naming the line.
    let good = "# comment\n\nandroidx.media3:media3-exoplayer:1.8.0 aar 1700000 sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\ncom.google.guava:guava:33.3.1-android jar 2918070 sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n";
    assert_eq!(validate_deps_txt(good).expect("valid deps.txt"), 2);
    for bad in [
        // wrong field count
        "androidx.media3:media3-exoplayer:1.8.0 aar 1700000\n",
        // coordinate not group:artifact:version
        "media3-exoplayer aar 1700000 sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        // type not aar|jar
        "androidx.media3:media3-exoplayer:1.8.0 zip 1700000 sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        // size not a positive integer
        "androidx.media3:media3-exoplayer:1.8.0 aar big sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        "androidx.media3:media3-exoplayer:1.8.0 aar 0 sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        // sha not hex64
        "androidx.media3:media3-exoplayer:1.8.0 aar 1700000 sha256=xyz\n",
        // duplicate coordinate
        "a.b:c:1 jar 10 sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\na.b:c:1 jar 10 sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        // comments only: present but pins nothing
        "# nothing pinned\n",
    ] {
        let d = validate_deps_txt(bad).expect_err("malformed deps.txt must be rejected");
        assert_eq!(d.code, "E3906", "{}", bad);
    }
    // Line number points at the offending line.
    let d = validate_deps_txt("# c\n\na.b:c:1 jar 10 sha256=nope\n").unwrap_err();
    assert_eq!(d.line, 3);
    assert!(ERROR_CODE_FIXES.iter().any(|(c, _)| *c == "E3906"));
}

#[test]
fn saf_facade_surface() {
    // Channel 3L seam 0.3: safCmd/safProgress known-template
    // facades. The host owns the SAF tree grant, metadata scan,
    // generated-file write, native-fd hash/copy streaming; Laghu
    // owns policy (classification spec, command choice) and holds
    // only scalar status/progress state — file bytes never cross
    // into Laghu state. Exact shapes only: safCmd(String)->String,
    // safProgress()->Int; any other shape falls through to app
    // glue like every unknown facade name.
    let src = "app \"Saf Bench\" package \"app.example.saf\" version \"0.3.0\" code 6\nfacade fun safCmd(cmd: String) -> String into safStatus effects [io]\nfacade fun safProgress() -> Int into safProgressPct effects []\nstate S { safStatus: String = \"\", safProgressPct: Int = -1 }\nscreen Main(state: S) { column { button(label = \"Grant folder\") { safCmd(\"grant\") } button(label = \"Scan\") { safCmd(\"scan|video=mp4,mkv;disc=chd,cue,bin,iso,pbp,m3u;save=srm,mcr\") } button(label = \"Poll\") { safProgress() } text(state.safStatus) } }";
    let prog = check_source(src).expect("saf bench shape checks");
    let (c, kt, manifest) = generate(&prog).unwrap();
    // Grant is the capability: no storage (or any) permission.
    assert!(!manifest.contains("uses-permission"),
        "saf bench must carry no permission: {}", manifest);
    for needle in ["ACTION_OPEN_DOCUMENT_TREE",
                   "takePersistableUriPermission",
                   "releasePersistableUriPermission",
                   "FLAG_GRANT_PERSISTABLE_URI_PERMISSION",
                   "contentBytesRead=0",
                   "revokedGrant",
                   "laghu-saf",
                   "external fun nativeSafHashFd(fd: Int): String",
                   "external fun nativeSafCopyFd(srcFd: Int, dstFd: Int): String",
                   "external fun nativeSafIoProgress(): Long",
                   "external fun nativeSafIoCancel()",
                   "renameDocument",
                   "atomicity=",
                   "handleSafTreeResult",
                   "requestCode == 54",
                   "(context as? MainActivity)?.safCommand(cmd)",
                   "(context as? MainActivity)?.safProgressPct()",
                   "detachFd()",
                   "openFileDescriptor"] {
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    // JNI symbols carry the declared package prefix.
    for needle in ["Java_app_example_saf_MainActivity_nativeSafHashFd(",
                   "Java_app_example_saf_MainActivity_nativeSafCopyFd(",
                   "Java_app_example_saf_MainActivity_nativeSafIoProgress(",
                   "Java_app_example_saf_MainActivity_nativeSafIoCancel(",
                   "laghu_sha256",
                   "g_saf_io_cancel",
                   "bufferBytes=262144"] {
        assert!(c.contains(needle), "generated C missing {}", needle);
    }
    // Plain app: no SAF byte surface at all (the labelled stub
    // resolves references; it carries no grant/scan/stream code).
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (c2, kt2, _m2) = generate(&plain).unwrap();
    for needle in ["laghu-saf", "nativeSafHashFd", "revokedGrant",
                   "ACTION_OPEN_DOCUMENT_TREE"] {
        assert!(!kt2.contains(needle), "plain host must not carry {}", needle);
        assert!(!c2.contains(needle), "plain C must not carry {}", needle);
    }
    // Wrong shape: safCmd(Int) is not the template facade — it
    // falls through to app-glue dispatch, and no SAF host/native
    // surface is generated for it.
    let wrong = "facade fun safCmd(cmd: Int) -> String into safStatus effects [io]\nstate S { safStatus: String = \"\" }\nscreen Main(state: S) { column { button(label = \"Go\") { safCmd(1) } text(state.safStatus) } }";
    let prog3 = check_source(wrong).expect("wrong-shape safCmd still checks as a facade");
    let (c3, kt3, _m3) = generate(&prog3).unwrap();
    assert!(kt3.contains("appFacade(context, \"safCmd\""),
        "wrong-shape safCmd must dispatch to app glue");
    assert!(!kt3.contains("laghu-saf") && !kt3.contains("nativeSafHashFd"),
        "wrong-shape safCmd must not generate the SAF host surface");
    assert!(!c3.contains("nativeSafHashFd"),
        "wrong-shape safCmd must not generate SAF native code");
}

#[test]
fn ui030_slice_checks_and_generates() {
    // 0.30.0: F1 clipped parallax scene/layer, F2 measured text,
    // F3 font roles, event-into-state, typed seams, switch +
    // sheet/dialog, contrast with waiver.
    let src = r##"
app "Scene" package "app.example.scene" version "0.1.0" code 1
font display { family = "sans-serif", weight = 700, axes = "opsz=32,WONK=0", tabular = true, opsz = 32 }
font body { family = "sans-serif", weight = 400, opsz = 14 }
contrast sky { foreground = "#FFFFFF", background = "#0A192F", min = 4.5 }
contrast deco { foreground = "#8C8C8C", background = "#FFFFFF", min = 4.5, waiver = "decorative; repeated in text" }
record PadEvent { button: Int = 0, axisX: F64 = 0.0, pressed: Bool = false }
record PlayCommand { title: String = "", resumeMs: Int = 0 }
record PlayResult { ok: Bool = false, message: String = "" }
event padInput: PadEvent into pad
event libraryChanged: String into libraryStatus
facade fun play(cmd: PlayCommand) -> PlayResult into play requires resumeMs effects [io]
state S {
    scrollY: Int = 0, enabled: Bool = false,
    showSheet: Bool = false, showDialog: Bool = false,
    padButton: Int = 0, padAxisX: F64 = 0.0, padPressed: Bool = false,
    libraryStatus: String = "", resumeMs: Int = 12345,
    playOk: Bool = false, playMessage: String = ""
}
screen Main(state: S) {
    column {
        scene(label = "Weather scene", height = 320, parallax = 0.35) {
            background {
                rect(x = 0, y = 0, w = 360, h = 320, color = "navy")
                layer(parallax = 0.2, scroll = state.scrollY) {
                    circle(cx = 300, cy = 60, r = 24, color = "amber")
                }
            }
            column {
                text("12:30", font = "display", color = "#FFFFFF", background = "#0A192F", maxLines = 1, ellipsize = "end")
            }
        }
        canvas(label = "Hero", height = 200) {
            layer(parallax = 0.35, scroll = state.scrollY) {
                rect(x = 0, y = 0, w = 360, h = 200, color = "navy")
            }
            drawText(text = "A long location name", x = 16, y = 40, size = 18, color = "#FFFFFF", background = "#0A192F", maxWidth = 320, ellipsize = "end", wrap = true, maxLines = 2, font = "display", fontScale = "system", align = "start")
            drawText(text = "plain", x = 16, y = 80, size = 14, color = "white")
        }
        switch(label = "Enabled", bind = state.enabled, font = "body")
        button(label = "Open sheet") { state.showSheet = true }
        button(label = "Play") { play(PlayCommand(title = "Track", resumeMs = state.resumeMs)) }
        sheet(label = "Options", open = state.showSheet) {
            text("Sheet", font = "body")
            button(label = "Close sheet") { state.showSheet = false }
        }
        dialog(label = "Confirm", open = state.showDialog, cancelable = true) {
            text("Sure?", font = "body")
            button(label = "OK") { state.showDialog = false }
        }
    }
}
"##;
    let prog = check_source(src).expect("0.30.0 slice should check");
    let table = effect_table_text(&prog);
    assert!(table.contains("font display"), "{}", table);
    assert!(table.contains("contrast sky"), "{}", table);
    assert!(table.contains("event padInput: PadEvent into pad"), "{}", table);
    assert!(table.contains("requires=resumeMs"), "{}", table);
    let (c, kt, _manifest) = generate(&prog).unwrap();
    // Native display list: clipped layer + measured text; plain
    // drawText keeps the legacy command (backwards compatible).
    assert!(c.contains("layer\\t%g\\t%g"), "canvas layer missing");
    assert!(c.contains("endlayer"), "endlayer missing");
    assert!(c.contains("mtext\\t%g\\t%g\\t%g\\t%s\\t%g\\t1\\t1\\t2\\tdisplay\\t1\\t0\\t#0A192F"),
        "measured text command missing");
    assert!(c.contains("text\\t%g\\t%g\\t%g\\t%s\\t%s"), "legacy text changed");
    // Typed facade queue flattens record + requires; switch toggles.
    assert!(c.contains("facade:play"), "facade queue missing");
    assert!(c.contains("g_state.enabled = !g_state.enabled"), "switch auto-toggle missing");
    // Host: fonts, scene clip/scroll, sheet/dialog, events, typed seams.
    assert!(kt.contains("object LaghuFonts"), "LaghuFonts missing");
    assert!(kt.contains("'opsz' 32") && kt.contains("'WONK' 0") && kt.contains("'tnum'"),
        "font axes/features missing");
    assert!(kt.contains("fontVariationSettings") && kt.contains("fontFeatureSettings"));
    assert!(kt.contains("sceneLayers") && kt.contains("clipToPadding = true"));
    assert!(kt.contains("android.app.Dialog") && kt.contains("Gravity.BOTTOM"));
    assert!(kt.contains("object LaghuEvents") && kt.contains("fun emitPadInput"));
    assert!(kt.contains("fun emitLibraryChanged"));
    assert!(kt.contains("data class PadEvent") && kt.contains("data class PlayCommand"));
    assert!(kt.contains("nativeSetPadButton") && kt.contains("nativeSetPlayOk"));
    assert!(kt.contains("laghuReqResumeMs"), "requires slot arg missing");
    // Negative codes E4001..E4008.
    let base = "state S { x: Int = 0, b: Bool = false }\n";
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ text(\"a\", parallax = 0.3) }} }}", base)).contains(&"E4001"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ layer(parallax = 0.3, scroll = state.x) {{ rect(x = 0, y = 0, w = 1, h = 1, color = \"red\") }} }} }}", base)).contains(&"E4001"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ canvas(label = \"c\", height = 100) {{ drawText(text = \"a\", x = 0, y = 10, size = 12, color = \"white\", ellipsize = \"end\") }} }} }}", base)).contains(&"E4002"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ canvas(label = \"c\", height = 100) {{ drawText(text = \"a\", x = 0, y = 10, size = 12, color = \"white\", maxWidth = 100, fontScale = \"big\") }} }} }}", base)).contains(&"E4002"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ text(\"a\", font = \"nope\") }} }}", base)).contains(&"E4003"));
    assert!(codes("font bad { weight = 700, axes = \"wght=400\" }\nstate S { x: Int = 0 }\nscreen M(state: S) { column { text(\"a\") } }").contains(&"E4003"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ scene(label = \"s\", height = 100) {{ column {{ text(\"a\") }} }} }} }}", base)).contains(&"E4004"));
    assert!(codes("record E { button: Int = 0 }\nevent pad: E into pad\nstate S { x: Int = 0 }\nscreen M(state: S) { column { text(\"a\") } }").contains(&"E4005"));
    assert!(codes("record R { ok: Bool = false }\nfacade fun go() -> R into go effects []\nstate S { x: Int = 0 }\nscreen M(state: S) { column { button(label = \"Go\") { go() } } }").contains(&"E4006"));
    assert!(codes("facade fun go() -> String into status requires missing effects []\nstate S { status: String = \"\" }\nscreen M(state: S) { column { button(label = \"Go\") { go() } } }").contains(&"E4006"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ sheet(label = \"s\", open = state.x) {{ text(\"a\") }} }} }}", base)).contains(&"E4007"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ switch(label = \"s\") }} }}", base)).contains(&"E4007"));
    assert!(codes("contrast low { foreground = \"#777777\", background = \"#FFFFFF\", min = 4.5 }\nstate S { x: Int = 0 }\nscreen M(state: S) { column { text(\"a\") } }").contains(&"E4008"));
    assert!(codes("contrast low { foreground = \"#777777\", background = \"#FFFFFF\", waiver = \"\" }\nstate S { x: Int = 0 }\nscreen M(state: S) { column { text(\"a\") } }").contains(&"E4008"));
    assert!(codes(&format!("{}screen M(state: S) {{ column {{ text(\"a\", color = \"#777777\", background = \"#FFFFFF\") }} }}", base)).contains(&"E4008"));
    assert!(!codes(&format!("{}screen M(state: S) {{ column {{ text(\"a\", color = \"#777777\", background = \"#FFFFFF\", contrastWaiver = \"decorative\") }} }}", base)).contains(&"E4008"));
}

#[test]
fn saf_catalogue_import_surface() {
    // Channel 3L bundle 1.1: when an app declares the catalogue
    // shape alongside safCmd, scan imports classified entries
    // (title/kind/uri/sizeKb metadata only) into Laghu state,
    // preserving favourite/playCount/resumeMs by URI across
    // rescans, and calls onCatalogue if declared. Apps without
    // the catalogue field (bench) carry no import surface; a
    // malformed catalogue shape is E3908, never silent.
    let src = "app \"Cat\" package \"app.example.cat\" version \"0.2.0\" code 2\nfacade fun safCmd(cmd: String) -> String into safStatus effects [io]\nrecord Entry { title: String = \"\", kind: String = \"\", uri: String = \"\", sizeKb: Int = 0, favourite: Bool = false, playCount: Int = 0, resumeMs: Int = 0 }\nstate S { catalogue: List<Entry> = [], safStatus: String = \"\", seen: Int = 0 }\nfun onCatalogue(inout state: S) { state.seen = state.catalogue.count }\nscreen Main(state: S) { column { button(label = \"Scan\") { safCmd(\"scan|video=mp4,mkv;disc=chd,cue\") } text(state.safStatus) } }";
    let prog = check_source(src).expect("catalogue shape checks");
    let (c, kt, _m) = generate(&prog).unwrap();
    for needle in ["nativeImportCatalogue", "catalogueNote"] {
        assert!(kt.contains(needle), "host missing {}", needle);
    }
    for needle in ["catalogueImported=", "preservedByUri=true"] {
        assert!(c.contains(needle), "C missing {}", needle);
    }
    assert!(c.contains("strchr(p, '\\n')") && c.contains("*q == '\\x1f'"),
        "catalogue import C escapes must be literal, not raw bytes");
    assert!(c.contains("Java_app_example_cat_MainActivity_nativeImportCatalogue("),
        "C missing catalogue import JNI");
    // Bench shape (safCmd, no catalogue): no import surface.
    let bench = "app \"B\" package \"app.example.b\" version \"0.4.0\" code 7\nfacade fun safCmd(cmd: String) -> String into safStatus effects [io]\nstate S { safStatus: String = \"\" }\nscreen Main(state: S) { column { button(label = \"Scan\") { safCmd(\"scan|video=mp4\") } } }";
    let prog2 = check_source(bench).expect("bench shape checks");
    let (c2, kt2, _m2) = generate(&prog2).unwrap();
    assert!(!kt2.contains("nativeImportCatalogue") && !c2.contains("nativeImportCatalogue"),
        "no-catalogue app must carry no catalogue import surface");
    // Malformed catalogue record: E3908.
    let bad = "app \"Bad\" package \"app.example.bad\" version \"0.2.0\" code 2\nfacade fun safCmd(cmd: String) -> String into safStatus effects [io]\nrecord Entry { title: String = \"\" }\nstate S { catalogue: List<Entry> = [], safStatus: String = \"\" }\nscreen Main(state: S) { column { button(label = \"Scan\") { safCmd(\"scan|video=mp4\") } } }";
    assert!(codes(bad).contains(&"E3908"), "{:?}", codes(bad));
}

#[test]
fn pad_pointer_stream_surface() {
    // Channel 3L seam 0.4: pad element delivers batched multi-touch
    // samples into a Laghu handler. The batch is written into the
    // bound String field, the handler runs, and the host clears the
    // field before any persist — transient pointer state is never
    // persisted. Derived gestures are pure Laghu over the batch
    // header via fieldInt (scaled-integer tokens, no float parse).
    // pointerStats() is a known-template facade (exact shape only)
    // reporting batches/samples/draws so idle cost is provable.
    let src = "app \"Pad Bench\" package \"app.example.pad\" version \"0.4.0\" code 7\nfacade fun pointerStats() -> String into padStats effects []\nstate S { batch: String = \"\", preset: String = \"bedroom\", taps: Int = 0, padStats: String = \"\" }\nfun onPad(inout state: S) { if (fieldInt(state.batch, \"pinchMilli\") > 1150) { state.preset = \"prominent\" } if (fieldInt(state.batch, \"ended\") == 1) { if (fieldInt(state.batch, \"maxPointers\") == 1) { if (fieldInt(state.batch, \"gestureMs\") < 300) { state.taps = state.taps + 1 } } } }\nscreen Main(state: S) { column { pad(label = \"Gesture pad\", height = 180, bind = state.batch) { onPad(state) } button(label = \"Pad stats\") { pointerStats() } text(state.preset) } }";
    let prog = check_source(src).expect("pad bench shape checks");
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(!manifest.contains("uses-permission"),
        "pad bench must carry no permission: {}", manifest);
    for needle in ["LaghuPadView", "LaghuPadStats", "ACTION_CANCEL",
                   "ACTION_POINTER_DOWN", "historySize",
                   "getHistoricalX", "requestDisallowInterceptTouchEvent",
                   "pinchMilli=", "maxPointers=", "gestureMs=",
                   "travelMilli=", "dragDxMilli=", "hist=",
                   "nativeSetBatch(", "LaghuPadStats.stats()"] {
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    // Transient: batch cleared after handler, pad path never persists.
    assert!(kt.contains("nativeSetBatch(\"\")"),
        "host must clear the batch field after the handler");
    // Gesture end drains facade + persists once (Channel 3L
    // 1.2a swipe-surf): motion batches refresh only, but an
    // ended/cancelled batch is one ordinary event, so a
    // handler-queued facade request (media load) runs now,
    // not at the next unrelated button.
    assert!(kt.contains("batch.contains(\"ended=1\")"),
        "pad gesture end must drain facade requests");
    assert!(kt.contains("batch.contains(\"cancelled=1\")"),
        "pad cancel must drain facade requests");
    // Ended-batch geometry (Channel 3L 0.3.0 swipe defect):
    // on ACTION_UP the pointer leaves the active map before
    // geometry, so drag from active pointers is always 0 and
    // an ended swipe can never fire. Ended drag must come
    // from the event centroid (evDragCx/evDragCy).
    assert!(kt.contains("evDragCx"),
        "ended pad batch must carry event-centroid drag");
    assert!(c.contains("laghu_builtin_fieldInt"),
        "generated C missing fieldInt builtin");
    // Unlabelled pad is E1001 (accessibility contract).
    let bad = "state S { batch: String = \"\" }\nscreen Main(state: S) { column { pad(bind = state.batch) { } } }";
    assert!(codes(bad).contains(&"E1001"), "{:?}", codes(bad));
    // Plain app: no pad surface at all.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (c2, kt2, _m2) = generate(&plain).unwrap();
    for needle in ["LaghuPadView", "LaghuPadStats", "pinchMilli"] {
        assert!(!kt2.contains(needle), "plain host must not carry {}", needle);
        assert!(!c2.contains(needle), "plain C must not carry {}", needle);
    }
    // Wrong shape: pointerStats(Int) falls through to app glue.
    let wrong = "facade fun pointerStats(n: Int) -> String into padStats effects []\nstate S { padStats: String = \"\" }\nscreen Main(state: S) { column { button(label = \"Go\") { pointerStats(1) } text(state.padStats) } }";
    let prog3 = check_source(wrong).expect("wrong-shape pointerStats still checks");
    let (_c3, kt3, _m3) = generate(&prog3).unwrap();
    assert!(kt3.contains("appFacade(context, \"pointerStats\""),
        "wrong-shape pointerStats must dispatch to app glue");
    assert!(!kt3.contains("LaghuPadStats.stats()"),
        "wrong-shape pointerStats must not use the template stats");
}

#[test]
fn transient_field_and_onback_surface() {
    // Channel 3L slice 1.0: shell state machine needs (a) a field
    // that resets to its default on every launch/restore (power
    // OFF) while sibling fields persist, and (b) a Laghu-owned
    // Back policy at the navigation root (Back never exits).
    // `transient` state fields serialize as an empty line and are
    // never restored; `fun onBack(inout state: S)` is called by
    // the host when system Back reaches the root, and its
    // presence means Back is always consumed.
    let src = "app \"Shell\" package \"app.example.shell\" version \"0.1.0\" code 1\nstate S { transient power: Bool = false, screen: String = \"library\", visits: Int = 0 }\nfun onBack(inout state: S) { state.screen = \"library\" }\nscreen Main(state: S) { column { button(label = \"Power\") { state.power = state.power == false } text(state.screen) } }";
    let prog = check_source(src).expect("shell shape checks");
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(!manifest.contains("uses-permission"),
        "shell must carry no permission: {}", manifest);
    // Transient: descriptor marks the field, serialize writes an
    // empty line, restore never assigns it.
    assert!(c.contains("f:power:Bool!"),
        "descriptor must mark transient field");
    assert!(c.contains("transient power: not persisted"),
        "serialize must skip transient value");
    assert!(c.contains("transient power: restore keeps default"),
        "restore must not assign transient field");
    // onBack: host consumes root Back through the Laghu handler.
    assert!(kt.contains("nativeOnBack()"),
        "host must call onBack handler at root");
    assert!(c.contains("nativeOnBack"),
        "generated C must expose nativeOnBack");
    // Plain app: no onBack surface, Back exits at root as before.
    let plain = check_source("state S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }").unwrap();
    let (_c2, kt2, _m2) = generate(&plain).unwrap();
    assert!(!kt2.contains("nativeOnBack"),
        "plain host must not carry onBack surface");
    // Misuse is E3907: transient in a record, wrong onBack shape.
    let bad_rec = "record R { transient x: Int }\nstate S { n: Int = 0 }\nscreen Main(state: S) { column { text(\"x\") } }";
    assert!(codes(bad_rec).contains(&"E3907"), "{:?}", codes(bad_rec));
    let bad_back = "state S { n: Int = 0 }\nfun onBack(x: Int) { }\nscreen Main(state: S) { column { text(\"x\") } }";
    assert!(codes(bad_back).contains(&"E3907"), "{:?}", codes(bad_back));
}

#[test]
fn core0301_record_cleanup_strings_sortwith_pow() {
    // 0.30.1: record-local scope-exit cleanup, string intrinsics,
    // pow + F64 exposed JNI, sortWith comparator, E4009 lint.
    let src = r##"
app "Core" package "app.example.core" version "0.1.0" code 1
record Item { id: Int = 0, title: String = "", value: Int = 0 }
fun before(a: Item, b: Item) -> Int {
    val x = a
    val y = b
    return y.value - x.value
}
fun score(state: S) -> F64 { return pow(2.0, 10.0) }
state S { items: List<Item> = [], label: String = "", total: Int = 0 }
screen Main(state: S) {
    column {
        text("Core ${state.label}")
        button(label = "Run") {
            var i = 0
            while (i < state.items.count) {
                val item = state.items[i]
                state.items[i].value = item.value + 1
                state.total = state.total + item.value
                i = i + 1
            }
            state.label = foldCase(substring("Héllo", 0, 4))
            state.items.sortWith(before)
        }
    }
}
"##;
    let prog = check_source(src).expect("0.30.1 core should check");
    // Mutation lint is a warning: check passes, warning recorded.
    assert!(prog.warnings.iter().any(|d| d.code == "E4009" && d.warning),
        "expected E4009 warning, got {:?}", prog.warnings);
    let (c, kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("laghu_rec_item_release(item)"), "scope-exit release missing");
    assert!(c.contains("laghu_rec_item_release(x)"), "comparator local release missing");
    assert!(c.contains("JNIEXPORT jdouble") && c.contains("nativeScore"),
        "F64 exposed JNI missing");
    assert!(kt.contains("external fun nativeScore(): Double"), "Kotlin F64 decl missing");
    assert!(c.contains("laghu_builtin_foldCase") && c.contains("laghu_builtin_pow"));
    assert!(c.contains("_sort_with(&g_state.items, laghu_before)"), "sortWith wiring missing");
    // Bad comparator shape is E3106.
    let bad = "record Item { value: Int = 0 }\nfun cmp(a: Item) -> Int { return a.value }\nstate S { items: List<Item> = [] }\nscreen M(state: S) { column { button(label = \"Go\") { state.items.sortWith(cmp) } } }";
    assert!(codes(bad).contains(&"E3106"), "{:?}", codes(bad));
}

#[test]
fn core0302_enum_brain_transient_arena_hit() {
    let src = include_str!("../examples/brain.laghu");
    let prog = check_source(src).expect("brain example checks");
    let (c, kt, manifest) = generate(&prog).unwrap();
    assert!(kt.contains("class LaghuBrain"), "brain bridge missing");
    assert!(kt.contains("object LaghuEnums") && kt.contains("unknown Mode variant"));
    assert!(!manifest.contains("LAUNCHER"), "brain manifest has launcher");
    assert!(c.contains("LaghuBrain_nativeSetMode") && c.contains("JNI_FALSE"));
    assert!(c.contains("LaghuPVInt xs"), "arena list local missing");
    assert!(codes(include_str!("../examples/bad-brain-screen.laghu")).contains(&"E4010"));
    assert!(codes(include_str!("../examples/bad-canvas-hit.laghu")).contains(&"E4011"));
    assert!(codes(include_str!("../examples/bad-arena-list-escape.laghu")).contains(&"E1801"));
    assert!(include_str!("../examples/lab.laghu").contains("rCore0302"));
    assert!(include_str!("../examples/lab.laghu").contains("enum LabMode"));
    // Device report 2026-12-22: arenaSum was 23, verdict expected
    // 20. [5,1,4] sorts to [1,4,5]; xs[0]=10; 10+4+5+3+1 = 23.
    let lab = include_str!("../examples/lab.laghu");
    assert!(lab.contains("arenaSum == 23"), "core0302 expected arenaSum regressed");
    assert!(!lab.contains("arenaSum == 20"), "stale core0302 expectation returned");
}

#[test]
fn f64_binary_temp_not_truncated() {
    let src = "state S { x: F64 = 0.0 }\nfun calc(state: S) -> F64 { val a = 1.5 + 2.25\n val b = 7.0 / 2.0\n return a + b + pow(2.0, 0.5) }\nscreen M(state: S) { column { text(\"x\") } }";
    let prog = check_source(src).expect("calc checks");
    let (c, _kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("double a"), "F64 local temp truncated: {}", c.lines().find(|l| l.contains(" a =")).unwrap_or(""));
    assert!(c.contains("double b"), "F64 div temp truncated");
    // Whole-number F64 literals must not emit as C ints: 7 / 2 is
    // integer division (device core0302 calcOk=0 on 0.30.5).
    assert!(c.contains("(7.0 / 2.0)"), "F64 literal emitted as int: {}", c.lines().find(|l| l.contains(" b =")).unwrap_or(""));
    assert!(!c.contains("(7 / 2)"), "integer division in F64 calc");
}

#[test]
fn core0303_state_sort_inplace_calc_hangul() {
    // State-aware comparator reads resident scores; mutation and
    // inout state params are rejected; plain comparator still ok.
    let src = "record App { id: Int = 0 }\nstate S { apps: List<App> = [], scores: List<Int> = [], r: String = \"\" }\nfun rank(state: S, a: App, b: App) -> Int { return state.scores[b.id] - state.scores[a.id] }\npub fun eval(state: S, expr: String) -> F64 { return parseF64Or(expr, 0.0) }\nfun helperSet(state: S, v: String) { }\nscreen M(state: S) { column { button(label = \"Go\") { state.apps.sortWith(rank) } } }";
    let prog = check_source(src).expect("state-aware sortWith checks clean");
    let (c, kt, _m) = generate(&prog).unwrap();
    assert!(c.contains("_sort_with_ctx(&g_state.apps"), "state comparator ctx wiring missing");
    assert!(c.contains("laghu_builtin_recompose"), "recompose intrinsic missing");
    assert!(c.contains("n->ref == 1"), "in-place unshared set missing");
    assert!(kt.contains("external fun nativeEval(expr: String): Double"), "one-crossing exposed decl missing: {}", kt);
    assert!(!kt.contains("nativeHelperSet"), "internal state+scalar helper must stay unexposed");
    let bad_mut = src.replace("return state.scores[b.id] - state.scores[a.id]",
        "state.scores[0] = 1\n return state.scores[b.id] - state.scores[a.id]");
    assert!(check_source(&bad_mut).is_err(), "mutating comparator must be rejected");
    let bad_inout = src.replace("fun rank(state: S,", "fun rank(inout state: S,");
    assert!(check_source(&bad_inout).is_err(), "inout comparator state must be rejected");
    assert!(include_str!("../examples/lab.laghu").contains("rCore0303"));
    let brain = check_source(include_str!("../examples/brain.laghu")).unwrap();
    let (_bc, bkt, _bm) = generate(&brain).unwrap();
    assert!(bkt.contains("external fun nativeEvaluate(expr: String): Double"), "brain one-crossing missing");
}

#[test]
fn discrete_controls_0310() {
    // Segmented/chip/stepper/progress, dynamic token colours,
    // styled sticky rows, textfield error contract, appearance
    // event, onLaunch, negative defaults (Cupboard & Cart bench).
    let src = "app \"Cupboard & Cart\" package \"app.example.cart\" version \"0.1.0\" code 1\n\
        event appearance: Bool into systemDark\n\
        record Row { title: String = \"\", tag: String = \"\", ink: String = \"#1C2438\", header: Bool = false }\n\
        state S { rows: List<Row> = [], segment: Int = 0, qty: Int = 1, filter: Int = -1, \
        systemDark: Bool = false, name: String = \"\", nameError: String = \"\", got: Int = 3, total: Int = 10 }\n\
        fun ink(state: S) -> String { if (state.systemDark) { return \"#F2EAD8\" } return \"#1C2438\" }\n\
        fun onLaunch(inout state: S) { state.got = 3 }\n\
        screen Main(state: S) { column(background = \"#EFE6D4\", windowBackground = \"#EFE6D4\") { \
        segmented(label = \"View\", bind = state.segment, options = \"Need|Have|All\", color = ink(state), background = \"#D8C3A5\", selectedColor = \"#FFFFFF\", selectedBackground = \"#22356E\") { state.got = state.segment } \
        progress(label = \"Progress\", value = state.got, max = state.total, color = \"#E9B44C\", background = \"#D8C3A5\") \
        progress(label = \"Ring\", value = state.got, max = state.total, style = \"ring\") \
        chip(label = \"Dairy\", selected = state.filter == 1, color = ink(state), background = \"#FFFDF8\", selectedColor = \"#FFFFFF\", selectedBackground = \"#22356E\") { state.filter = 1 } \
        stepper(label = \"Quantity\", bind = state.qty, min = 0, max = 99) \
        textfield(hint = \"Name\", bind = state.name, error = state.nameError, errorColor = \"#B3261E\") { state.nameError = \"\" } \
        list(state.rows, height = 400, sticky = true, label = \"Items\", stickyBackground = \"#D8C3A5\") { row { \
        text(item.title, color = item.ink, background = \"#FFFDF8\", size = 17, header = item.header, radius = 14) \
        button(label = item.tag, color = \"#FFFFFF\", background = \"#B3261E\", hideWhenEmpty = true) { state.got = itemIndex } } } } }";
    let prog = check_source(src).expect("discrete controls check clean");
    let (c, kt, m) = generate(&prog).unwrap();
    for needle in ["nativeOnLaunch", "button2:", "text:c=%s", "g_state.filter = -1"] {
        assert!(c.contains(needle), "generated C missing {}", needle);
    }
    for needle in ["emitAppearance", "stickyHeaderFor", "accessibilityLiveRegion = 1",
                   "Decrease Quantity", "nativeSetSegment", "nativeSetQty"] {
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    assert!(m.contains("Cupboard &amp; Cart"), "manifest label not XML-escaped: {}", m);
    // Label contract and bind/options shape are designed errors.
    for bad in [
        "state S { seg: Int = 0 }\nscreen M(state: S) { column { segmented(bind = state.seg, options = \"A|B\") } }",
        "state S { seg: Int = 0 }\nscreen M(state: S) { column { segmented(label = \"V\", bind = state.seg, options = \"Only\") } }",
        "state S { seg: Bool = false }\nscreen M(state: S) { column { stepper(label = \"Q\", bind = state.seg) } }",
        "state S { got: Int = 0 }\nscreen M(state: S) { column { progress(value = state.got, max = 10) } }",
    ] {
        assert!(check_source(bad).is_err(), "bad discrete control accepted: {}", bad);
    }
}

#[test]
fn material_spacing_0310() {
    // Generic material/spacing update: token material on every
    // surface, stack/flow gaps, no visible scrollbar, switch token
    // colours, status-bar contract, row card + tag, E4012 whitelist.
    let src = "app \"Material Bench\" package \"app.example.material\" version \"0.1.0\" code 1\n\
        record Row { title: String = \"\", detail: String = \"\", tag: String = \"\", action: String = \"\", edit: String = \"\", card: String = \"#FFFDF8\", ink: String = \"#1C2438\", tagBg: String = \"#B3261E\", tagInk: String = \"#FFFFFF\", topEdge: String = \"#FFFFFF\", border: String = \"#D8C3A5\", lift: Int = 3 }\n\
        state S { rows: List<Row> = [], segment: Int = 0, filter: Int = 0, haptics: Bool = true, dark: Bool = false, got: Int = 3, total: Int = 10, name: String = \"\", nameError: String = \"\" }\n\
        fun ground(state: S) -> String { if (state.dark) { return \"#11182B\" } return \"#EFE6D4\" }\n\
        fun lift(state: S) -> F64 { return 2.0 }\n\
        screen Main(state: S) { column(background = ground(state), windowBackground = ground(state), statusBarIcons = \"auto\", paddingX = 16, paddingY = 12, gap = 12) { \
        row(gap = 12) { text(\"Cupboard\", size = 28, weight = 1) button(label = \"Settings\", radius = 14, elevation = lift(state), shadowDirection = \"downRight\", shadowSoftness = 0.65, topEdgeColor = \"#FFFFFF\") { state.filter = 0 } } \
        segmented(label = \"View\", bind = state.segment, options = \"Need|Have|All\", background = \"#D8C3A5\", selectedBackground = \"#22356E\", selectedColor = \"#FFFFFF\", radius = 16, elevation = 1, selectedElevation = 3, gap = 4, padding = 4) { state.got = state.segment } \
        flow(columnGap = 8, rowGap = 8) { chip(label = \"Produce\", selected = state.filter == 0, background = \"#FFFDF8\", selectedBackground = \"#22356E\", selectedColor = \"#FFFFFF\", radius = 999, elevation = 1, selectedElevation = 3, shadowDirection = \"downRight\", shadowSoftness = 0.7) { state.filter = 0 } } \
        switch(label = \"Haptic feedback\", bind = state.haptics, background = \"#FFFDF8\", thumbColor = \"#FFFDF8\", checkedThumbColor = \"#FFFFFF\", trackColor = \"#D8C3A5\", checkedTrackColor = \"#22356E\", radius = 14, elevation = 2) \
        textfield(hint = \"Search\", bind = state.name, error = state.nameError, background = \"#FFFDF8\", radius = 14, elevation = 2, gap = 4) { state.nameError = \"\" } \
        list(state.rows, height = 600, sticky = true, label = \"Items\", background = ground(state), paddingX = 4, rowGap = 12, scrollbar = false, stickyBackground = \"#22356E\", stickyColor = \"#FFFFFF\", stickyRadius = 14, stickyElevation = 3, stickyInset = 4) { \
        row(background = item.card, radius = 18, elevation = item.lift, shadowAlpha = 0.28, shadowDirection = \"downRight\", shadowSoftness = 0.72, topEdgeColor = item.topEdge, borderColor = item.border, borderWidth = 1, paddingX = 16, paddingY = 12, gap = 8, actionGap = 8) { \
        text(item.title, color = item.ink, size = 17, bold = true) \
        text(item.detail, color = item.ink, size = 14, hideWhenEmpty = true) \
        text(item.tag, color = item.tagInk, background = item.tagBg, size = 13, bold = true, hideWhenEmpty = true, tag = true, radius = 999) \
        button(label = item.action, color = \"#FFFFFF\", background = \"#22356E\", hideWhenEmpty = true, radius = 12, elevation = 2) { state.got = itemIndex } \
        button(label = item.edit, color = item.ink, background = \"#D8C3A5\", hideWhenEmpty = true, radius = 12, elevation = 1) { state.got = itemIndex } } } } }";
    let prog = check_source(src).expect("material/spacing source checks clean");
    let (c, kt, _m) = generate(&prog).unwrap();
    for needle in ["row:bg=%s", "tag=1", "el=%lld", "ag=8", "tc=%s"] {
        assert!(c.contains(needle), "generated C row spec missing {}: {}", needle, c);
    }
    for needle in ["LaghuMaterialDrawable", "LaghuFlowLayout", "setGaps",
                   "isVerticalScrollBarEnabled = false", "isHorizontalScrollBarEnabled = false",
                   "switchColors", "LaghuMaterial.window", "\"auto\"",
                   "clipChildren = false", "clipToPadding = false",
                   "shadowDirection", "topEdge", "selectedElevation"] {
        // shadowDirection/topEdge/selectedElevation are source tokens;
        // generated host carries their values, checked below.
        if matches!(needle, "shadowDirection" | "topEdge" | "selectedElevation") { continue; }
        assert!(kt.contains(needle), "generated host missing {}", needle);
    }
    assert!(kt.contains("\"downRight\""), "shadow direction value missing from host");
    // Plain background / sheet / textfield still pull the helper in.
    for plain in [
        "state S { t: String = \"\" }\nscreen M(state: S) { column { text(state.t, background = \"#FFFDF8\", padding = 8) } }",
        "state S { open: Bool = false, name: String = \"\" }\nscreen M(state: S) { column { textfield(hint = \"Name\", bind = state.name) sheet(label = \"S\", open = state.open) { text(\"x\") } } }",
    ] {
        let p = check_source(plain).expect("plain surface checks clean");
        let (_c, kt, _m) = generate(&p).unwrap();
        assert!(kt.contains("LaghuMaterial"), "material helper missing for plain surface");
    }
    // E4012: unknown/duplicate args, vocabularies, scrollbar,
    // status contract, discrete shapes.
    for bad in [
        "state S { t: String = \"\" }\nscreen M(state: S) { column(sparkle = true) { text(state.t) } }",
        "state S { t: String = \"\" }\nscreen M(state: S) { column(gap = 8, gap = 12) { text(state.t) } }",
        "state S { t: String = \"\" }\nscreen M(state: S) { column { text(state.t, shadowDirection = \"sideways\") } }",
        "state S { t: String = \"\" }\nscreen M(state: S) { column { text(state.t, radius = \"round\") } }",
        "state S { t: String = \"\" }\nscreen M(state: S) { column { text(state.t, gap = -4) } }",
        "state S { items: List<String> = [] }\nscreen M(state: S) { column { list(state.items, scrollbar = true) { text(item) } } }",
        "state S { t: String = \"\" }\nscreen M(state: S) { column(statusBarIcons = \"auto\") { text(state.t) } }",
        "state S { t: String = \"\" }\nscreen M(state: S) { column(windowBackground = \"#EFE6D4\", statusBarIcons = \"light\") { text(state.t) } }",
        "state S { seg: Int = 0 }\nscreen M(state: S) { column { segmented(label = \"V\", bind = state.seg, options = \"Only\") } }",
        "state S { f: Int = 0 }\nscreen M(state: S) { column { chip(label = \"C\") { state.f = 1 } } }",
        "state S { got: Int = 0 }\nscreen M(state: S) { column { progress(label = \"P\", value = state.got, max = 10, style = \"pie\") } }",
    ] {
        let codes = codes(bad);
        assert!(codes.contains(&"E4012"), "expected E4012 for {:?}, got {:?}", bad, codes);
    }
    // Sheet/dialog/switch shape stays E4007.
    assert!(codes("state S { x: Bool = false }\nscreen M(state: S) { column { switch(label = \"s\") } }").contains(&"E4007"));
}
