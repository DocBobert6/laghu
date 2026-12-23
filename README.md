# Laghu

Laghu is a small language for Android apps. It compiles to native ARM64 code. There is no garbage collector in your app logic, and there is no borrow checker either.

Some numbers first, because they are the reason this exists. All of them were measured on a Pixel 10a, and the raw reports are in `evidence/`.

Source size is the number people quote, so here it is with its
limits attached. In a cold run on 2026-12-18, ten fresh model
sessions wrote the same five unseen briefs. Laghu contestants got
only the cookbook, the error-code reference, and the hello example.
They wrote 10,247 bytes in 5 files. Kotlin/Compose contestants,
working from the brief alone, wrote 76,356 bytes in 33 files. That
is 7.45x less source. The other half matters just as much: Laghu
attempts took 4 to 8 checker runs per brief to get clean, where
Kotlin mostly passed first try, because models know Kotlin from
training and the Laghu cookbook was thin. A re-run of the Laghu side
with the dense `llms.txt` reference produced 12,738 bytes in 5
files, which is 5.99x against the first run's Kotlin figure, and it
took 6 checker runs in total across all five briefs. The source got
somewhat bigger and the fix loops mostly vanished. Both runs used
the same model family, token counts are chars/4 estimates of source
written rather than platform counts of a whole session, the Kotlin
side was not re-run the second time, and completeness was judged
from source, not on a device. The method and the limits are in
`evidence/TOKEN-COLD-RUN.md` and `evidence/TOKEN-COLD-RERUN.md`.
Quote the ratio with the iteration counts or not at all.

The UI-state workload we use as a gate (10,000 items, snapshot, mutate about 1%, diff, layout, 1,000 iterations) runs in 48.0ms in Laghu on 2026-12-18, 66.7ms on 2026-12-19 (version 0.28.4), 74.9ms on 2026-12-20 (version 0.29.0), 65.5ms on 2026-12-22 (version 0.30.1), and 44.6ms in the latest saved run on 2026-12-22 (version 0.30.3, copiedNodes=111000 after in-place unshared assignment), so treat 44.6ms to 74.9ms as a dated range from one phone, not a fixed constant. The 0.29.0 run is one run-all pass, plugged in, checksum 399537 as before. The 8.2ms step up from 0.28.4 is labelled likely seam growth plus run variance. That cause is not proven, and no cause is claimed here. Saved runs show a step from 54.2ms (0.17.2) to 74.1ms (0.21.0). We bisected it on the host: the only gate-path change in that window was the 0.21.0 SoA stored layout, and a host replica of the exact workload (checksum 399537) runs about 1.6x slower in SoA form than AoS form. Column storage wins scans and loses mutation-heavy path copying; that trade is the cause. Detail in evidence/GATE-BISECT.md. Version 0.28.3 adds the reclaim fix: column memcpy leaf copy and a pointer-identity diff fast path. Host gate harness, interleaved medians on a shared host, 102.8ms before and 91.9ms after, checksum 399537 both. Device runs: gate 66.0ms on 0.28.3 on 2026-12-19, down from 71.5ms on 0.28.2, 66.7ms on 0.28.4 the same day (53 PASS, 0 FAIL), and 74.9ms on 0.29.0 on 2026-12-20 (51 PASS, 0 FAIL). Idiomatic Kotlin on ART took 348.1ms on 2026-12-18 for the same work. Against the latest Laghu run that is about 7.8x slower. A hand-optimised Kotlin version using a shallow snapshot and identity diff got to 46.4ms warm, close to the latest Laghu run. We are not claiming Kotlin can't be fast. The claim is narrower: in Laghu the fast shape is the default, and the compiler keeps you in it.

A hello-world APK is 74KB (74,253 bytes in the current build, target SDK 36, 16 KB aligned native library). The full conformance app, Laghu Lab, is 276KB (apkKb=276 in the latest report). It has ten screens and tests its own claims on the device. The latest saved run, version 0.29.0 on 2026-12-20, is 51 PASS and 0 FAIL, gallery codes=87, with manual PARTIAL lines for share-in, deep link, hot reload base process, and GPU canvas context. The count is 51, not the 53 of 0.28.4, because tracker was not run in this pass and the report was not saved from inside the app. No line that ran failed. Earlier saved runs are in the evidence folder too, seventeen reports in all, none with a FAIL. The 0.29.0 report is evidence/reports/laghu-lab-report-20261220-190023.txt. Its imeA11y applied counters read 0 in run-all because nobody typed during that run; the manual Phase 8 session recorded them nonzero, as noted below. Version 0.28.4 fixes audit-found silent truncation: state String fields are compiler-sized from assignments (the layout report field holds the full report), over-cap string copies end with a visible ...[truncated] marker, report and task buffers are sized for their payloads, and node allocation is checked. The 0.28.4 device run is also saved in evidence.

The canvas renderer is ours, OpenGL ES, and it held 120.1fps with p99 frame time 8.35ms and zero jank in the frame test. A 10 second sustained run stayed at 120.0fps with thermal status 0 at both ends. Those are point samples from one phone, not a promise about yours.

Memory, matched app against matched app with the same screens and data: 92.6MB PSS at rest for Laghu, 94.6MB for Kotlin. During animation Laghu was 94.0MB after we fixed buffer pooling. Before that fix it was 142.7MB, and the defect log says so. We would rather show the bad number and the fix than quietly drop it.

Collections got a matched comparison too, same counts and checksums both sides. Adding 5,000 strings to a Set took 1.927ms in Laghu and a 2.0ms median in Kotlin's HashSet. That win is narrow, and it comes with structural sharing, which HashSet does not offer. The previous Laghu version took 81.3ms for the same adds because dedup was a linear scan. Map lookup over 10,000 entries averaged 1.19 probes per get, 0.921ms for 10,100 gets, checksum 149,985,000 on both sides. Generic records over 10,000 items checksum to 49,995,000 on both sides. Kotlin's erased generics were faster on that one workload, 0.8ms median against 3ms, and the report says so.

Source size: writing the same five small apps took 8,959 bytes of Laghu across 5 files and 30,100 bytes of Kotlin/Compose across 15 files. That is 3.36x. The same person wrote the briefs and both sides, so treat that as biased until a cold run exists. The protocol and results are in the evidence folder. Nobody should quote the 3.36x without that caveat, including us. The cold runs near the top of this README supersede that figure. Any battery claim stays labelled pending. Drain testing so far is 60 second scenarios that each moved one gauge step. In the 0.29.0 run the energy line is a plugged-in point read (batteryPct=55, batteryTempC=36.9) and drainIdle, drainAnim, and drainFetch are all not run yet. A 10 minute plus unplugged run is owed before anyone says Laghu saves battery, and those drain runs are scheduled after this public release by the maintainer decision recorded in the evidence.

## Why

Android apps lose state in boring ways. Rotation. Process death. A permission revoked while the app was in the background. Work that outlives the screen that started it. None of this is exotic, and all of it ships.

Laghu tries to make those cases hard to write. App state is one serializable value. Saving it, restoring it after process death, and hot reloading new code into it are the same path, not three features. Permissions are capabilities you hold, not booleans you check and forget. Effects like network access, blocking, and waking the radio are inferred by the compiler, so a draw function that tries to do IO is a compile error with a name you can read.

Budgets are declared in the source and enforced. Memory caps, startup caps, APK size caps, wakeups per day, vendored dependency size. If a build goes over, the build fails and tells you which cap. A budget that only prints a warning is decoration.

The name is Sanskrit. Laghu means light, small, swift. In prosody a laghu is a light syllable. It seemed honest for a language whose hello world is 74KB.

## What it is for

Canvas-heavy apps first: emulators, media players, weather, game library frontends, small games. After that, single-purpose apps that care about size, startup, and battery. There is a working game library written in Laghu that scans a folder you grant it, reads names and metadata only, and launches a separate emulator app. There is a habit tracker. There is a browser shell around GeckoView, because browsers belong in the territory but a web engine does not. The engine stays Mozilla's. The chrome, tabs, history, and budgets are Laghu. That APK is 200MB, almost all of it GeckoView.

What Laghu is not for: launchers hosting widgets and accessibility services. Those need deep framework integration and Kotlin is better at it. Cross-platform is refused on purpose. So is server use. If you need those, use something else, we won't be offended. Keyboards are possible future territory. Nothing for them is built or tested yet, so treat that as a direction, not a feature.

## How it works

One file per screen. No XML, no Gradle, no manifest editing. The manifest is generated from the capabilities and effects your code actually uses. Checking a file takes milliseconds. A build is one command to a signed APK.

State uses structural sharing, so a snapshot is a retained root pointer, not a copy. Lists of records are stored as field columns, which the compiler picks; you can ask it to explain the layout and it will. Strings are copy-on-write with small strings inline. Generics exist and specialize by default: when a call site determines the type, the compiler clones the function for that type. Dictionary passing is the fallback for a generic whose type no call site determines, and it is labelled as such. Result and Option exist for computation, though they can't live in state yet. That is a known ceiling, listed below.

Dependencies are vendored. You copy the source into `vendor/`, the build counts it against your budget cap, and there is no registry to trust or to go down. If enough people use Laghu and ask for a registry, that conversation can happen then. Empty shelves help nobody.

Minimum Android is API 29. ARM64 only. MIT licence.

Version 0.30.0 is a UI and seams release, built from what real apps forced. Parallax is legal only on clipped background layers inside a scene or canvas, and the checker rejects it on flow children. Canvas text can declare maxWidth with ellipsize, wrap, maxLines, a font role, and system font scale, measured and clipped by the host. Font roles declare family, weight, variable axes, features, tabular figures, and optical size per role. A scene puts a background layer behind foreground content. Declared events land typed records in state with no polling and no idle frames. Facade commands can carry typed records and required state fields, checked at compile time. Switch, sheet, and dialog are declared primitives. Declared colour pairs must meet a WCAG contrast floor or carry a labelled waiver. Dependency roots in deps.txt resolve transitives into a pinned deps.lock with hashes, and the build can prove two APKs share one signer before an install-over. None of this is device-proven yet. The Lab verdict for the new slice reads PARTIAL until it runs on a phone, and the ceilings are stated in the cookbook: font axes need a device font that carries them, contrast covers literal pairs only, and an event with no live activity is dropped and labelled.

Version 0.30.1 is a core correctness release, built from what a real foreign-host app forced. Record locals cloned on binding now release at scope exit and before every return, so a comparator binding two records per comparison no longer leaks; a memcheck harness gates live records and RSS growth in CI. Strings gained codepoint iteration, substring, case folding, prefix and index search, and parse-with-fallback, so a host no longer transports codepoints one crossing at a time. Case folding is Unicode simple folding over ASCII, Latin, Greek, and Cyrillic ranges; multi-char folding and locale rules stay a stated ceiling. pow returns F64, an exposed function returning F64 crosses JNI as a real Double instead of silently having no implementation, and sortWith sorts any state list with a named pure comparator over a stable merge sort. Collection mutation inside a loop now draws a warning, not an error, because it path-copies the leaf every iteration. Lab 0.30.1 ran on the Pixel on 2026-12-22: 53 PASS, 0 FAIL, gate 65.5ms, core0301 PASS.
Version 0.30.2 is the all-apps audit release. Enum state fields get a generated host vocabulary, and an unknown variant throws in Kotlin and returns false from the native setter instead of silently coercing to a default. Brain mode builds a library with no dummy screen: the generated LaghuBrain bridge carries typed setters and getters, exposed functions, and serialize and restore, and the manifest has no launcher activity. Transient state fields restore to their default. Arena list locals are scratch collections freed whole at block end. SAF status and pad batches push through declared events instead of polling and string parsing. Canvas hit regions declare their label and size, and the checker enforces the 48 minimum that canvas pills used to bypass. String buffers rotate eight deep, and a shape matrix links taskless, widgetless, brain, enum, SAF, and pad builds with undefined symbols as errors. Lab 0.30.3 ran the core0302 verdict on the Pixel on 2026-12-22 and it read FAIL for one reason: arenaSum was 23 and the verdict expected 20. The arithmetic is 10+4+5+count(3)+1=23, so the arena list behaved and the expectation was wrong. Version 0.30.4 fixes the expectation.


Version 0.30.3 is the index and calculator release, built from what the openLauncher fork measured on device: search held 6 to 9 times faster than the Kotlin baseline, while index build and calculator barely moved on 0.30.1. A sortWith comparator may now declare a leading read-only state parameter and rank by resident scores or records, instead of precomputing keys into elements; mutating or effectful comparators are compile errors. Indexed assignment and append mutate in place when list nodes are unshared, and still path-copy when a snapshot is retained, so snapshots are never disturbed. A pub exposed function may take scalar parameters beside its state parameter, so a whole calculator expression crosses JNI once and returns in the same call, instead of once per codepoint plus evaluate plus get-value. recompose composes Hangul jamo and Latin combining sequences, and case folding recomposes its result, so decomposed labels order by syllable. Host benchmark shapes are in tests/bench_0303.py with correctness gated and timings printed, labelled host. Lab 0.30.3 ran on the Pixel on 2026-12-22: 54 PASS, 1 FAIL, core0303 PASS, gate 44.6ms with copiedNodes=111000 and checksum 399537. The one FAIL was the core0302 expectation above, fixed in 0.30.4. The fork rebuild is still the index and calculator proof in a real app.

Version 0.30.4 is a verdict fix. It changes no language semantics: the Lab core0302 arena expectation moves from 20 to the correct 23, the FAIL line now names the expected value and the alias and calculator checks, and a regression test pins the arithmetic. Lab 0.30.4 ran on the Pixel on 2026-12-22: 53 PASS, 2 FAIL, gate 46.2ms. One FAIL was core0302 calcOk=0. The cause was codegen, not the verdict: whole-number F64 literals printed without a decimal point, so 7.0 / 2.0 became C integer division 7 / 2. Version 0.30.5 emits F64 literals with a decimal point everywhere, and the FAIL line now prints the calculator values. The other FAIL was startupBudget coldStartMs=3217 against a 2000 cap. Every earlier saved run reads 46ms to 78ms, including 53ms on the same-size 0.30.3 build, and the gate in the same run was a normal 46.2ms. That reads as a first-launch outlier, likely install-time compilation or scheduling, not a code regression. The cause is not proven from one run, and a repeat launch is owed before anyone claims either way.

## Latest device evidence

Phase 7 added the expanded cookbook, llms.txt, the compiler module split, Play compliance work, and the Material preset. Phase 8 checked the IME and accessibility declarations on the phone: applied input type, autofill hint, IME action, live region, custom action, and focus order counters were all nonzero, while composing events stayed at zero because that keyboard commits directly. The game library scanned 22 games from a granted folder with cover placeholders labelled and no game bytes read. The tracker entry persisted. On 2026-12-20 Lab 0.29.0 ran on the same phone: 51 PASS, 0 FAIL, gate 74.9ms, gallery codes=87, startupBudget coldStartMs=51 with apkKb=276 and nativeLibKb=324 against a 336 cap. Four lines stayed PARTIAL for manual steps (gpu, shareIn, deepLink, hotReload) and the drain lines were not run, so the battery claim stays pending. The saved report is in the evidence folder.

## Known ceilings

This list is part of the pitch, not fine print.

Generics cover scalar, String and record payloads, plus List over a type parameter when a call site determines the element type. Generic Set and Map parameters are not built. A generic with no concrete call site falls back to dictionary passing, which supports return, equality and passing on, and a mixed generic keeps those dictionary limits on its body. Set exists for String and Int state fields. Its contains, add and remove checks use a hashed index over the stored entries, and insertion order is kept. Map lookup uses the same index. The index holds up to four snapshots at a time, the first lookup on a snapshot builds it, and the load factor is capped at one half, so the index takes 4 bytes per slot of transient memory. Map keys are not interned; each entry caches its key hash instead. The depth work behind this (generic records, Set, hashed Map) has run on the Pixel, and so has the follow-up that hashed the Set and tuned the index. Version 0.28.0 is the saved report with 53 PASS. Set adds went from 81.3ms with linear dedup to 1.927ms hashed. Map probes per get went from 2.01 to 1.19. Collections work on state fields, and there are no closures. Hot reload replaces native logic, not the host view tree. Text shaping goes through the platform, it isn't ours. Energy drain at 60 seconds was one battery gauge step for every scenario, so we have instrumentation and no drain claim. The 10 minute drain scenarios exist in Lab and are scheduled after this public release. TV, car, gamepad, and foldable hardware have not been tested. The browser spike measures startup and memory per tab; scroll performance and Gecko session-state serialization are not done.

If one of those ceilings is your whole app, Laghu is the wrong tool today.

## Questions sceptics ask

**Where is Material 3?** There is a preset, not the library. One
declaration, `theme = "material"`, styles the generated host with
Material-like colours, filled and fully rounded buttons, outlined
text fields, and a 16sp body type scale. It uses platform views
only, so no Material library is linked and the size numbers above
do not change. Dynamic colour and a dark variant are not built yet,
and canvas drawing is untouched by the preset. If your app needs
the full Material 3 component set today, Compose is the honest
answer.

**Does TalkBack work?** The host builds real platform views, so
TalkBack walks a real view tree. Labels and hints are compile
errors when missing, touch targets under 48dp are refused, and
`liveRegion`, `customAction`, and `focusOrder` are checked
declarations rather than afterthoughts. The ceiling: this has not
been audited by TalkBack users, and a canvas still needs its label
and whatever text alternative your app owes people.

**What about widgets?** A Laghu app can declare home-screen widget
lines rendered from its own state value, and the weather example
does. Hosting other apps' widgets inside a Laghu launcher is
refused territory. That needs deep framework integration, and
Kotlin is better at it.

**Play Billing and Firebase?** Not built. The facade mechanism is
how they would arrive: a declared host intrinsic with named
effects, a declared permission, and results delivered into a state
field. Billing and Firebase facades are planned after the public
release, in that shape, with no SDK linked into apps that do not
declare them. Until then, an app that needs them today should not
pick Laghu.

**Can I ship to Play?** The build produces an APK, and
`./build.sh --aab` (or `LAGHU_AAB=1`) produces an Android App
Bundle from proto-format resources. The generated manifest targets
SDK 36, and the native library is linked with 16 KB page alignment
and checked with `llvm-readelf` on every build. The ceiling is
plain: bundles are signed with the debug key here, a Play upload
has not been tested, and you would sign with your own keystore
before any real submission. Signing history, plainly: earlier builds could change signer
between builds, which forced an uninstall and lost app state.
The fix landed on 2026-12-20 and is built to keep one debug
identity so install-over keeps app state: the key lives at
~/.android/debug.keystore (the standard Android debug location,
generated once, never committed), a legacy build/debug.keystore
is adopted there on first use, and CI passes
LAGHU_DEBUG_KEYSTORE_B64 from a secret or caches that file.
LAGHU_KEYSTORE points at an explicit keystore and a missing
file fails the build instead of silently changing identity.
Every build prints the signer certificate fingerprint. The
ceiling: a bench app still changed signer between consecutive
builds after that fix landed, so signing stability across
builds is not yet proven on a device. Check the printed
fingerprint before installing over an existing app. If it
differs, uninstall first and expect state to reset. The size
report also breaks native and generated-source bytes down by
seam (seamNativeBytes, seamGenBytes), so when a size cap moves,
the growth that caused it is named in the same log.

**iOS or Kotlin Multiplatform?** Refused on purpose. Laghu is
Android only, ARM64 only, API 29 and up. The correctness claims
come from modelling Android lifecycle, permissions, and process
death directly. A shared-code story would dilute exactly that.
Cross-platform is a different product, and other tools do it well.

**Why no closures?** Named top-level functions only, and that is a
decision, not a missing feature. Collection operations like
`filter` and `map` take a named pure function. A name can be
effect-checked, found in a stack of diagnostics, and read in a
diff. Captured state is where Android apps quietly rot, so the
language makes you write the function and pass what it needs.

**Hand-tuned Kotlin matched your 46.4ms number. Why learn this?**
Because 46.4ms took a shallow snapshot, an identity diff, and the
discipline to keep both. In Laghu that shape is the default, the
compiler refuses the shapes that lose state or block the draw path,
and budgets fail the build instead of decorating a dashboard. If
your team already writes that Kotlin reliably and ships it, the
honest answer is that Laghu buys you less. The claim was never that
Kotlin cannot be fast.

**Is it one giant file?** The compiler started as a single file and
no longer is. It is split into modules for lexing, parsing,
checking, effects, code generation, host generation, and the
toolchain, with the map at the top of `src/main.rs`. Apps are one
file per screen, with imports and modules for shared code, and
dependencies are vendored source counted against a declared cap.

**What about dependency cycles?** They do not compile. An import
cycle is a named error, and the repair is a shared third module
both sides import. That is stricter than most build systems and it
is deliberate: a cycle is usually two modules that should admit
they are one, or a boundary nobody drew.

**Generic Set and Map? Result in state?** After the public
release, in that order of honesty. Generics specialize per
concrete call site today, including `List<T>`, but generic Set and
Map parameters are refused with a named error. Result and Option
work in computation and cannot live in state yet, because state
must stay a serializable value. Both ceilings are listed above
with the rest, and neither is hidden behind a roadmap promise.

**Keyboards?** Possible future territory, nothing more. An input
method needs deep framework integration of the same kind that
ruled out launchers and accessibility services. Nothing for
keyboards is built or tested, so treat the mention as a direction
the project may explore, not a feature you can plan around.

## Evidence

`evidence/` holds the saved Lab reports, the pre-release audit, a benchmarks summary, and a defect log. The defect log includes the embarrassing ones: a state migration bug that greeted the user with a temperature instead of a name, a binder parcel crash, a shader precision mismatch that made CRT toggles do nothing. Each entry says what broke, why, and what regression test guards it now.

Claims in this README carry their ceilings because that is the deal. If a number here ever stops matching the evidence folder, the evidence folder wins and the README is wrong.

## Editor support

There is a VS Code extension in `vscode-laghu/`. It highlights `.laghu` files, runs `laghu check --json` on open and save, and shows each diagnostic with the compiler's repair suggestion attached. The `Laghu: Preview` command renders the host preview for the current file in a side panel. Set `laghu.compilerPath` if the compiler binary is not on your PATH.

To try it, open the `vscode-laghu` folder in VS Code and press F5, or package it with `npx @vscode/vsce package` and install the resulting `.vsix`.

## Quickstart

You need a Rust toolchain and, for building APKs, the Android SDK
and NDK. Checking code needs neither Android tool.

Build the compiler and check an example:

    cargo build --release
    ./target/release/laghu check examples/hello.laghu

Run the test suite the way CI does:

    ./ci.sh

Build an APK (needs the Android SDK/NDK paths `build.sh` expects;
read the top of that script first, it names them):

    ./build.sh examples/hello.laghu build/hello.apk

For an Android App Bundle instead, add `--aab` and name the
output `.aab`. Play upload is not tested yet; see the FAQ.

The examples worth reading first are `hello.laghu`, then
`weather.laghu`, then `lab.laghu` if you want the conformance
app that tests the claims on a device.
