# Laghu, Complete Audit Before Phase 6

Date: 2026-12-18. Authorised by the maintainer. Sources: REMAINDER-PLAN.md,
SPEC.md, LAB-PLAN.md, prototype README/CHECKLIST, benchmarks
DEVICE-RESULTS.md, saved reports in evidence/reports/,
memory topic laghu-language.md, and fresh test runs for this audit.

## Fresh test evidence (this audit)

- `cargo test`: **52 passed, 0 failed**.
- `tests/run_tests.sh`: **ALL EXAMPLE TESTS PASSED** (incl. JNI race
  harness O2+ASan/UBSan, property/fuzz/snapshot/replay, all negative
  E-code examples, Phase 3/4/5 wiring blocks).
- Saved Lab reports on file: 7 reports, PASS counts 29/36/43/39/42/54/49,
  **FAIL=0 in every saved report**. Latest (0.24.0): 49 PASS, PARTIALs
  only shareIn/deepLink (manual external triggers, proven earlier) and
  hotReload in non-dev base process (PASS proven in reload window).
- No saved run-all report exists yet for 0.25.x (Phase 5). Phase 5
  device evidence is screenshots/video verdicts, not a saved report.

## Direct answers

**Is everything passed?** Everything that has been run on device has
passed or been honestly labelled PARTIAL; no saved report contains a
FAIL. But "everything passed" is not the same as "everything tested":
the missing-tests list below is real.

**Have all issues been fixed?** Every defect found on device has been
fixed and retested on device, with two classes of exception: (1) defects
fixed in the latest build whose retest the maintainer has now completed for CRT
0.25.4 (GPU PASS, toggles work, curvature visible to the maintainer eye, 2026-12-18);
(2) labelled ceilings that are design limits, not defects, listed below.
No known open crash or silent-failure defect remains.

**Missing tests still needed:** see table section C. The claim-blocking
ones are: Phase 5 run-all saved report; thermal verdict device run;
longer drain differentiation; cold-contestant vibe benchmark before any
public token claim; TV/car/gamepad/fold real-hardware (deferred by
the maintainer's word); browser scroll/session-restore depth; IME composition
with a composing keyboard.

## A. Phase-by-phase evidence table

| Phase | Claim | Evidence | Status |
|---|---|---|---|
| Lab 0.5–0.12 | 8 sections, state/render/effects/android/concurrency/memory/interop/toolchain | Saved report 29 PASS 0 FAIL, gate 48.0ms checksum exact | Device-proven |
| 0.1 | Gate beats Kotlin on ART | Idiomatic Kotlin 348.1ms vs Laghu 48.0ms = 7.3x; hand-optimised Kotlin 46.4ms warm = parity labelled | Device-proven, nuance labelled |
| 0.2 | Token efficiency | 3.36x model vibe, bias labelled, 0 fix iterations both sides | Host; cold-contestant owed before public claim |
| 0.3 | Energy drain | 60s scenarios all -2500uAh = one gauge step, indistinguishable | Instrumentation proven; differentiation NOT proven, needs 10min+ |
| 1.1–1.5 | Migration, collections, checker, host diet, facades | Report 36 PASS; hello 742KB→62KB | Device-proven |
| 1.6/1.7 | Memory/startup/size budgets | PSS 98MB vs 256 cap; 49ms first frame | Device-proven |
| 2.1–2.5 | Hot reload, replay, preview, testing, docs | Reload PASS probe=v2 state hash identical; report 39 PASS | Device-proven; ceiling native-logic only |
| 2.6 | Matched memory | Rest 92.6 vs 94.6MB Kotlin; animation spike located | Device-proven |
| 3.1/3.2 | Library real app + image pipeline | 22 games, romBytesRead=0, Atomic alpha.76 in-game launch PASS | Device-proven |
| 3.3 | Memory machinery | Animation PSS 142.7→94.0MB, native 51.6→12.8MB, trim, SoA stored scan 0.041 vs 0.086ms | Device-proven; mmap assets not built |
| 3.4 | Form factors | Size classes/TV/car detection/gamepad focus built | Phone only; TV/car/gamepad/fold hardware deferred by the maintainer |
| Tracker | Utility second app | Entry persist through process death PASS | Device-proven core; reminder/export/toggle verdicts partially collected |
| 4.1–4.5 | Generics, Result, modules, IME/a11y, security | Report 54 PASS; imeA11y PASS declared+applied counters | Device-proven; composition keyboard-dependent |
| Browser spike | GeckoView facade | PASS example.org, engineUp 2024ms, PSS 190MB 1 tab / 219MB 5 tabs (~7MB/tab), restore 1–7ms | Device-proven spike; scroll frames not measured, Gecko session state not serialized |
| 4 consolidation | Verdict fix, vendored cap, generic List/Map | Report 49 PASS 0 FAIL | Device-proven |
| 5.1–5.4 | Own GPU renderer, CRT, thermal | Frame PASS 120.1fps p99 8.35ms zero jank Mali-G715; CRT all toggles + curvature the maintainer's eye PASS 0.25.4 | Renderer/CRT device-proven; thermal verdict NOT yet device-run; no 0.25.x saved run-all |

## B. Pillar audit

1. **Android correctness by construction**, lifecycle, capabilities,
   migration, process-death restore, permission-at-use, security audit,
   cleartext refusal: device-proven. Gaps: PiP/media-session/QS-tile
   facade depth unbuilt; notification actions unbuilt; fold posture
   framework ceiling.
2. **Performance/energy contracts**, effects inferred, budgets enforced
   (energy/memory/startup/size/vendored), radio batching, trim, pooling:
   device-proven. Gaps: drain differentiation unproven at gauge floor;
   radio tail unmeasured; thermal sustained verdict uncollected;
   per-handler allocation is proxy, not trace.
3. **State as values**, structural sharing, SoA stored, hot reload,
   replay, migration, Map/generic collections: device-proven. Gaps:
   Result/Option not state-serializable; dictionary List<T>/Map E3402;
   Set E3101; map get linear; checker Unknown escape hatch, no
   missing-return check, record/list locals ceiling.

## C. Missing tests / uncollected verdicts (ranked)

Claim-blocking before public claims:
1. Cold-contestant vibe benchmark (public token claim gate).
2. Longer drain runs 10min+ (any drain win claim).
3. Phase 5 saved run-all report + thermal verdict device run.
4. Attorney trademark search (public launch gate, Phase 6.3).

Thoroughness, not claim-blocking:
5. TV/car/gamepad/fold real hardware (deferred by the maintainer, do not work now).
6. IME composition with composing keyboard; TalkBack full pass on Library/Tracker/Browser/CRT.
7. Browser: scroll-frame measurement, Gecko session-state serialization, content-blocking/reader/downloads (growth path, not claims).
8. Library/Tracker full verdict sweep: search/favourites/rescan/rotation, reminder denied/export, revoked grant on device.
9. Weather widget real 3h background job long-run; search-focus-after-refresh.
10. TSan (sandbox unavailable, labelled); fuzz corpus growth + sanitizer CI (Phase 6.1).
11. Save/restore direct x100 Laghu measurement (currently extrapolated, no win claimed).
12. Repeat/median matched-memory runs (currently point samples).

## D. Defect history, all fixed?

Fixed and device-retested: schema-migration "Hello 72", status-bar insets,
diagnostics misreporting (fetch counters, JNI sums, verdict borrowing,
layout-text verdict lines), widget placement, ACCESS_NETWORK_STATE crash,
TransactionTooLarge state-in-Bundle, reload bundle exec-bit silent death,
history chainValid, Matched missing-symbol, JNI thread-race segfault,
cover placeholder hex-escape, GeckoView AndroidX deps crash, CRT
black-canvas (scissor/double-buffer), CRT toggle bit-encoding, CRT shader
precision link. Each gained a regression test or build guard.

Open defects: **none known**. Open ceilings (labelled, not defects):
native-only hot reload; platform text shaping; Result not in state;
generic payload limits; map linear get; fold posture; HWUI fallback
retained; browser engine size 200MB; Gecko session state; mmap assets;
PiP/media-session; checker escape hatch.

## E. Where Laghu stands vs Kotlin / Rust / Swift / Slint / Hylo

Measured numbers only; unmeasured comparisons labelled as such.

- **vs Kotlin/Compose:** UI-state gate 48.0 vs 348.1ms idiomatic ART
  (7.3x), parity vs hand-optimised Kotlin (46.4ms), Laghu makes the
  fast shape default/enforced. Matched memory lighter at rest
  (92.6 vs 94.6MB) and animation (94.0 vs 98.3MB after pooling).
  Token surface 3.36x smaller, bias-labelled, cold run owed. Check
  ~3–6ms vs Kotlin compile seconds (host). Hello APK 62–74KB vs
  Kotlin stdlib floor ~700KB unshrunk. Kotlin wins: ecosystem, Compose,
  Android API breadth, widgets/a11y/IME maturity, hiring. Laghu wins:
  contracts enforced, state values, no GC/borrow checker, size.
- **vs Rust:** No head-to-head device benchmark exists, honest gap.
  Host proxies: Laghu gate shape derives from Rust structural-sharing
  proxy 83.3ms vs Kotlin 566ms host. Rust wins maturity, crates,
  systems scope, safety proof depth. Laghu wins Android-specific
  contracts, UI/state built in, no borrow-checker lifetimes, token
  surface. Claim: narrower and Android-shaped, not "better Rust".
- **vs Swift:** No measurement. Swift has official Android SDK, no
  SwiftUI on Android. Laghu wins declarative UI in-language on Android;
  Swift wins language maturity/ecosystem elsewhere. Unmeasured.
- **vs Slint:** Host only: Slint minimal build ~783s fresh, binary
  13.7MB stripped, warm incremental 2.18s; Laghu check ms, apps
  62KB–254KB (browser engine excepted). Slint wins shipping today,
  cross-platform, Rust/C++ hosts. Laghu wins one language, value
  state, Android lifecycle/energy/memory contracts. Kill criterion
  stands per target app.
- **vs Hylo:** No measurement; Hylo value-semantics theory relevant,
  not ready to use. Laghu is device-proven on Android today; Hylo is
  research. Unmeasured beyond that.

## F. If the audience grew big, serious competitor assessment

Honest tiers:
- **Niche standard (reachable):** indie/performance Android devs,
  emulator/media/library frontends, AI-assisted builders drawn by
  token economics + repair diagnostics. Evidence: two real apps,
  browser spike, measured wins in its territory.
- **Influence (likely if published well):** contracts (energy/memory/
  vendored budgets), state-as-values, effect tables are ideas Kotlin/
  Rust/Slint communities can borrow; envy-and-borrow is a real outcome.
- **Largely used / serious Kotlin competitor (hard, lottery + years):**
  requires ecosystem gravity Laghu does not have: libraries, IDE
  tooling, hiring pool, Google/AndroidX alignment, multi-maintainer
  bus factor, release cadence against Android yearly changes.

Moat: combination, not any single feature, Android-only scope,
correctness/energy/memory contracts enforced by compiler, state as
serializable values (hot reload = process death = replay), native
no-GC/no-borrow-checker, one-file screens, ms checks, Lab conformance
with device numbers. A competitor must copy the combination and the
evidence discipline, not a syntax.

Gaps that decide it: ecosystem/libraries (near zero), maintainer
capacity (single-threaded pace is the risk), IDE/debugger depth,
text shaping, accessibility depth vs Compose, Android-version churn,
trademark/licence/repo not yet public, cold-contestant proof owed.
Serious competitor in its territory: yes, plausibly. Serious general
Kotlin replacement: no, and by design, launchers/IME/a11y services
stay Kotlin, browsers are facade-hosted, cross-platform refused.

## G. Phase 6 readiness

Ready to start Phase 6 on the maintainer's word. Recommended order inside it:
6.1 fuzz/sanitizer CI first (protects everything), 6.2 spec decisions
closure with Phase 0–5 evidence, 6.3 launch prerequisites only on
explicit word (attorney search, licence, repo). Collect the Phase 5
run-all + thermal verdict before or alongside 6.1 so the saved-report
chain has no gap.

Addendum, 2026-12-18: several items above have since closed. The cold token run ran (7.45x source size, fix iterations stated, TOKEN-COLD-RUN.md). Phase 5 saved run-all exists (50 PASS) and the thermal verdict ran (120.0fps sustained, status 0). Phase 6 closed (51 PASS). Generic records, Set, and hashed Map landed and ran on device; hashed Set adds took 1.927ms against a 2.0ms Kotlin HashSet median. Latest saved run is 0.28.0, 53 PASS, 0 FAIL, twelve reports in all. CI runs on GitHub and the repository exists, private at the time of writing. Keyboards moved to possible future territory, nothing built. Still owed: 10 minute plus drain before any battery claim, TV/car/gamepad/fold hardware, browser scroll and session-state depth. The maintainer chose the register screen as the trademark basis; no attorney search is planned.

Addendum, 2026-12-20: latest saved Lab run is 0.29.0, 51 PASS, 0 FAIL, gate 74.9ms, gallery codes=87, saved as reports/laghu-lab-report-20261220-190023.txt. Seventeen reports in all, none with a FAIL. Gate dated range is 48.0ms (2026-12-18) to 74.9ms (2026-12-20) on one phone. The step up from 66.7ms on 0.28.4 is labelled likely seam growth plus run variance, cause not proven. PASS count fell from 53 because tracker was not run and the report was not saved from inside the app, not because a line failed. Signing history: earlier builds could change signer and force an uninstall with state loss. The 2026-12-20 fix is built to keep one debug identity and prints the signer fingerprint each build, but a bench app still changed signer between consecutive builds after the fix, so install-over stability is not yet device-proven. Still owed: 10 minute plus unplugged drain before any battery claim, scheduled after the public release. In the 0.29.0 run the drain lines were not run and the energy line was a plugged-in point read.

Addendum, 2026-12-27: the repository cleanup repositioned Laghu as a language for complete Android apps and embedded app cores. The plain MIT License replaced the old draft licence file. Current device evidence is Lab 0.30.5 on 2026-12-22: 55 PASS, 0 FAIL, 4 PARTIAL manual lines, gate 45.6ms, startup budget 64ms, twenty saved reports in all. The paired launcher benchmark is recorded in BENCHMARKS.md with its real-dataset flaw. Earlier addenda above are historical records and keep the latest-run statements that were true on their dates.

