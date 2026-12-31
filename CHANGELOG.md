# Changelog

This file records shipped versions and the device evidence attached to them. Failed runs stay in the record with their causes. Host and CI results are labelled as host and CI results. Nothing here calls a feature device-proven unless a saved device report or a recorded device verdict supports it.

## 0.31.0, 2026-12-31

Added discrete controls driven by the Cupboard & Cart pantry bench: `segmented` and `stepper` bound to Int state fields (host writes the bind before the handler, like `switch`), `chip` with a Bool selected expression, and `progress` bar/ring over Int expressions. All four carry the E1001 label contract; segmented/stepper bind and options shapes are E4012 (sheet/dialog/switch shape stays E4007).

Colour arguments now accept String expressions over state (token fields or String-returning functions), so skins are semantic token values computed in Laghu rather than host constants. `visible`, `hideWhenEmpty`, `radius`, `elevation`, `padding`, dynamic labels, and state-driven `haptic` apply across flow controls. `textfield` gained an inline error contract (`error = state.<String>`, empty means valid, polite live region) and a change handler for live search. List rows take per-item style arguments (colour, background, size, bold, header flag, radius, hide-when-empty, haptic), consecutive row buttons share one horizontal row, `sticky = true` pins the current header row while scrolling, and the row signature hashes every row so a middle row changing state rebinds.

`fun onLaunch(inout state: S)` runs once per process start after restore, before the first frame, for versioned first-launch seeding. `event appearance: Bool into <field>` delivers the system night mode on process start. Fixed negative Int/F64 defaults (`filter: Int = -1`) silently defaulting to 0 in state and record constructors, and XML-escaped the manifest label so names with `&` package correctly.

The Cupboard & Cart Build 1 device gate then proved the mechanics on the Pixel (Need/Have flips, progress, add/validation/stepper, search/filter, edit/delete, sticky scroll, persistence) and found the visual gaps this line still had: touching stacks and chips, clipped shadows, a visible list scrollbar, a full-width NEED bar overlapping row actions, flat slabs with no directional shadow or top light, colour-only dark elevation, white status-bar icons washed out on tan, and a teal switch off palette.

Generic material and spacing update on the same untagged 0.31.0 line (versionCode 58, no tag): material tokens (`radius`, `elevation`, `shadowColor`, `shadowAlpha`, `shadowDx`, `shadowDy`, `shadowSoftness`, `shadowDirection`, `topEdgeColor`, `topEdgeWidth`, `borderColor`, `borderWidth`, `selectedElevation`) on surface primitives with numeric token expressions over state; a derived lighter top edge so dark elevation is not colour-only; spacing scale 4/8/12/16/24/32dp with `gap`/`rowGap`/`columnGap`, a wrapping `flow` primitive, directional padding, `weight`, and `align`; no-clip containers/lists/rows/root so shadows are not cut by parents; lists never show a visible scrollbar (`scrollbar = true` is refused); switch thumb/track colours from skin tokens; `windowBackground` plus `statusBarIcons = "auto"|"dark"|"light"` as one contrast contract; row-template card material with `gap`/`actionGap` and wrap-width `tag = true` text that cannot overlap row actions; sticky-header material tokens. Unknown or duplicate primitive arguments are loud E4012 errors with a per-primitive whitelist, closing the silent-ignore gap; discrete-control shape errors moved from E4007 to E4012. Android ceilings are labelled: the platform owns final shadow blur and theme shadow alphas (direction offsets the casting outline, softness balances ambient/spot alpha), system-bar icons are dark-on-light or light-on-dark only, and the physical screen edge still clips, so gap/padding must reserve shadow room there.

Host and CI evidence only for the material/spacing visuals until Robert passes the Cupboard & Cart fix build on his Pixel; nothing in this update is device-proven yet. Apps pin the exact Laghu commit plus 0.31.0/code58. Latest tagged release remains 0.30.5.

## 0.30.5, 2026-12-22

Fixed whole-number `F64` literals in generated code. Rust formatting had printed `7.0` as `7`, so generated C evaluated `7 / 2` as integer division. The compiler now emits a decimal point for floating literals in C, generated Kotlin, state and record defaults, and formatted Laghu output. A regression test pins `(7.0 / 2.0)` in generated C and rejects `(7 / 2)`.

Lab 0.30.5 ran clean on the Pixel 10a: 55 PASS, 0 FAIL, 4 PARTIAL manual lines, gate 45.6ms, startup budget 64ms, gallery codes 100. The report is saved as `evidence/reports/laghu-lab-report-20261222-213400.txt`.

The paired launcher benchmark on 0.30.5 found search about 7.6x faster synthetic and 8.6x faster on real apps, with matching checksums. Brain load read 1.24ms median. Index build, calculator, and backup decisions remained slower than the Kotlin baseline. Schedule math was close to parity. The real dataset counts differed by one app because each benchmark flavour counted the other package, so the real hash and real index result were not comparable.

## 0.30.4, 2026-12-22

Corrected the Lab `core0302` arena expectation from 20 to 23. The device value was right: sorted values became 10, 4, and 5 after assignment, plus a count of 3 and one string check. The FAIL line gained the expected value and the alias and calculator checks. A regression test pins the arithmetic.

Lab 0.30.4 then reported 53 PASS and 2 FAIL. One FAIL was `core0302 calcOk=0`, caused by the floating literal defect fixed in 0.30.5. The other was a startup budget reading of 3217ms against a 2000ms cap. Earlier saved runs read 46ms to 78ms, including 53ms on the same-size 0.30.3 build, and the gate in the same run was a normal 46.2ms. That was assessed as a first-launch outlier, with the cause labelled unproven. The 0.30.5 startup reading of 64ms supports the outlier assessment without proving its cause.

## 0.30.3, 2026-12-22

Added state-aware `sortWith`. A comparator may declare a leading read-only state parameter and rank elements by resident scores or records. Mutating or effectful comparators are compile errors.

List append and indexed assignment now update in place when nodes are unshared. Shared snapshots still path-copy. The mutation warning no longer fires for those two shapes in loops.

Added one-crossing exposed functions. A `pub` function may take scalar parameters beside its state parameter, so a host can send a whole calculator expression across JNI once and receive the result in the same call.

Added `recompose` for Hangul jamo and Latin combining sequences. Case functions recompose their results. Other-script composition remains a ceiling.

Lab 0.30.3 reported 54 PASS and 1 FAIL. `core0303` passed. The gate read 44.6ms with `copiedNodes=111000`, down from 300000 before in-place unshared assignment. The single FAIL was the incorrect `core0302` expectation corrected in 0.30.4.

## 0.30.2, 2026-12-22

Added generated host vocabulary for enum state. An unknown variant throws in Kotlin and returns false from the native setter instead of silently becoming a default. Unknown saved indexes keep the default and are counted as type-changed during migration.

Brain mode became a real library shape with no dummy screen. The generated `LaghuBrain` bridge carries typed setters and getters, exposed functions, serialize, restore, and reset. The manifest has no launcher activity.

Added transient state fields, arena list locals, typed SAF status and gamepad events, canvas hit-region labels with a checked 48 minimum, rotating string buffers, and a shape matrix that links taskless, widgetless, brain, enum, SAF, and pad builds with undefined symbols treated as errors.

The `core0302` device verdict first ran inside Lab 0.30.3 and failed on the incorrect arena expectation described above. It passed in the clean 0.30.5 run.

## 0.30.1, 2026-12-22

Fixed record-local cleanup. Records cloned on binding now release at scope exit and before every return. A memcheck harness gates live records and resident memory growth in CI.

Added string codepoint iteration, substring, case folding, prefix and index search, and parse-with-fallback functions. Case folding is Unicode simple folding over ASCII, Latin, Greek, and Cyrillic ranges. Multi-character folding and locale rules remain ceilings.

Added `pow`, exposed `F64` returns across JNI as a real double, stable `sortWith`, and a warning for collection mutation shapes that path-copy on every loop iteration.

Lab 0.30.1 reported 53 PASS and 0 FAIL on the Pixel 10a. The gate read 65.5ms and `core0301` passed.

## 0.30.0, 2026-12-21

Added clipped parallax background layers, scene layers, measured and wrapped canvas text, per-role font declarations, generic declared events into state, typed facade seams, switch, sheet, and dialog primitives, a compile-time contrast floor with labelled waivers, transitive dependency resolution into a pinned lockfile, and a signing identity check for install-over builds.

The release notes at the time labelled this slice not device-proven. Later Lab runs exercised the combined 0.30 line on device. Font axes still need a device font that carries them, contrast checks cover literal colour pairs, and an event with no live activity is dropped and labelled.

## 0.29.0, 2026-12-20

Added host support driven by a clock app: per-app package and version identity, wall-clock and time-zone intrinsics, row switches, inline buttons, and multiple widgets.

Lab 0.29.0 reported 51 PASS and 0 FAIL, gate 74.9ms, gallery codes 87, startup 51ms, `apkKb=276`, and `nativeLibKb=324` against a 336 cap. Four manual lines stayed PARTIAL. Drain lines were not run, so no battery claim followed.

Signing history belongs in this entry. Earlier builds could change signer between builds, forcing an uninstall and losing app state. The fix kept one debug identity at the standard Android debug keystore location, adopted a legacy keystore there when present, allowed an explicit keystore path, failed on a missing explicit file, and printed the signer fingerprint. A bench app still changed signer after the first fix landed, so install-over stability was not called proven from host evidence alone.

## 0.28.4, 2026-12-19

Fixed silent string truncation. State string fields are compiler-sized from assignments, over-cap copies end with a visible truncation marker, report and task buffers are sized for their payloads, and node allocation is checked.

Lab 0.28.4 reported 53 PASS and 0 FAIL. The gate read 66.7ms.

## 0.28.3, 2026-12-19

Added a gate reclaim fix: column memcpy leaf copy and a pointer-identity diff fast path. Host gate medians moved from 102.8ms to 91.9ms with the same checksum. Device gate readings moved from 71.5ms on 0.28.2 to 66.0ms on 0.28.3 and 66.7ms on 0.28.4.

## 0.28.2, 2026-12-19

Hardened generated C after an external audit. Navigation mutex handling, thread creation failure, and capacity guards were tightened.

## 0.28.1, 2026-12-19

Fixed audit findings in generated C allocation and navigation guards, aligned version reporting, and dated public metrics.

## 0.28.0, 2026-12-19

First public release. The repository became public with the cookbook, dense model reference, compiler module split, Play compliance work, Material preset, evidence folder, and saved Lab reports.

Lab 0.28.0 reported 53 PASS and 0 FAIL. The source-size cold run and rerun were published with their iteration counts and limits. Battery drain remained pending. Play upload remained untested.

## Before 0.28.0

The language was built in slices against bench apps rather than finished first. The Lab grew section by section across state, rendering, effects, Android correctness, concurrency, memory and layout, interop, and toolchain checks.

Notable device findings from that period include a schema migration defect that greeted the user with a temperature instead of a name, a binder parcel crash from putting full serialized state in a Bundle, hot reload permission and JNI symbol defects, a GeckoView dependency merge crash, canvas shader precision defects, and an animation memory reading of 142.7MB before buffer pooling brought it to 94.0MB. The defect log records causes and regression guards.

The UI-state gate also regressed during this period, from 54.2ms on 0.17.2 to 74.1ms on 0.21.0. A host bisect identified column storage as the gate-path change. Column storage helped scans and hurt this mutation-heavy workload. That trade is recorded in `evidence/GATE-BISECT.md`.
