# Laghu

Laghu is a small native language for Android apps and app cores. It compiles to ARM64 code. App state is a serializable value, budgets are enforced by the compiler, and app logic has no garbage collector. There is no borrow checker either.

Use it in two ways. Build a complete Laghu app when the screens are canvas-heavy or the job is narrow enough to fit the language well. Or embed a Laghu brain inside a Kotlin or Compose app and give it the state, search, ranking, policy, and budget-sensitive logic while Kotlin keeps the framework-heavy interface.

That boundary is deliberate. Kotlin is stronger where an app needs deep Android integration or a large component ecosystem. Laghu is strongest where state must survive process death, work must stay inside declared limits, and small native code matters.

Current release: **0.30.5**, checked on a Pixel 10a on 2026-12-22. Laghu Lab reported **55 PASS, 0 FAIL, and 4 PARTIAL** manual lines. The UI-state gate took **45.6ms**, and the startup budget line read **64ms**. The startup figure is process start to first frame callback and can understate a cold start after a warm relaunch. The saved report is in [`evidence/reports/`](evidence/reports/laghu-lab-report-20261222-213400.txt).

## Measured results

Device numbers below are from one Pixel 10a unless marked host. They are dated samples, not constants. Raw reports and method notes are in [`evidence/`](evidence/).

| Measure | Result | Limit |
| --- | ---: | --- |
| Hello APK | 74,253 bytes | Target SDK 36, ARM64, 16 KB aligned native library |
| Laghu Lab APK | 315,917 bytes, `apkKb=308` | 55 PASS, 0 FAIL, 4 PARTIAL in the 0.30.5 run |
| UI-state gate | 45.6ms latest; 44.6ms to 74.9ms across saved runs | 10,000 items, snapshot, mutate about 1%, diff, layout, 1,000 iterations |
| Same gate in Kotlin | 348.1ms idiomatic Kotlin on ART | Hand-optimised Kotlin reached 46.4ms warm, close to Laghu |
| Launcher search, synthetic | 4.29ms Laghu brain, 32.7ms Kotlin baseline | About 7.6x faster, checksums matched |
| Launcher search, real apps | 0.97ms Laghu brain, 8.39ms Kotlin baseline | About 8.6x faster, checksums matched |
| Launcher brain load | 1.24ms median | One-time load in the paired benchmark |
| Launcher index build | 759.8us Laghu, 417.9us Kotlin | Laghu was about 1.8x slower |
| Launcher calculator | 493.7us Laghu, 327.9us Kotlin | Laghu was about 1.5x slower |
| Launcher backup decisions | 552us Laghu, 203us Kotlin | Laghu was about 2.7x slower |
| Launcher schedule math | 734us Laghu, 708us Kotlin | Close enough to call parity for this run |
| Matched memory at rest | 92.6MB PSS Laghu, 94.6MB Kotlin | Same screens and data; point sample |
| Matched memory in animation | 94.0MB PSS Laghu, 98.3MB Kotlin | Laghu was 142.7MB before buffer pooling was fixed |
| Canvas frames | 120.1fps, p99 8.35ms, zero jank | A 10 second sustained run held 120.0fps; one phone, point samples |

The launcher pair has one flaw that belongs to the benchmark, not to either implementation. Each flavour counted the other benchmark package, so the real dataset read 142 apps in the baseline and 143 in the fork. Synthetic checksums matched, including schedule. The real dataset hash and real index result are not comparable in that pair.

The gate comparison also needs its other half. Idiomatic Kotlin was much slower, but a hand-optimised Kotlin version using a shallow snapshot and identity diff reached parity. Laghu's claim is narrower: the fast shape is the default, and the compiler keeps the program in it.

## Quickstart

Checking code needs a Rust toolchain. Building an APK also needs the Android SDK and NDK paths named at the top of `build.sh`.

Build the compiler and check the smallest example:

```sh
cargo build --release
./target/release/laghu check examples/hello.laghu
```

Run the same gate CI runs:

```sh
./ci.sh
```

Build an APK:

```sh
./build.sh examples/hello.laghu build/hello.apk
```

For an Android App Bundle, use `./build.sh --aab examples/hello.laghu build/hello.aab`. A Play upload has not been tested. Sign a real submission with your own keystore.

Start with [`examples/hello.laghu`](examples/hello.laghu) for a complete app, [`examples/brain.laghu`](examples/brain.laghu) for an embedded core, and [`examples/lab.laghu`](examples/lab.laghu) for the conformance app. The full index is in [`examples/README.md`](examples/README.md).

## Why state is a value

Android apps lose state in ordinary ways. The device rotates. The process dies. A permission is revoked while the app is in the background. Work outlives the screen that started it.

Laghu makes app state one serializable value. Saving it, restoring it after process death, migrating it to a new schema, replaying recorded operations, and hot reloading native logic all use related paths instead of separate mechanisms. Permissions are capabilities held by code that needs them. Effects such as network access, blocking, and waking the radio are inferred, so a draw function that tries to do IO is a compile error.

Budgets are declared in source and checked during the build. They can cover memory, startup, APK size, native library size, wakeups, background intervals, and vendored dependency size. Going over a cap fails the build and names the cap.

The name is Sanskrit. Laghu means light, small, and swift. In prosody, a laghu is a light syllable.

## Two modes

### Complete app

A complete Laghu app declares its state, screens, tasks, widgets, notifications, facades, and budgets in Laghu source. The compiler generates native code, a thin Kotlin host for Android surfaces, and a manifest from the capabilities the program uses. There is no XML and no Gradle file for the app author to maintain.

This mode suits emulators, media players, weather apps, game library frontends, small games, and other single-purpose apps where canvas drawing and state handling carry most of the work.

### Embedded brain

Brain mode builds a library with no dummy screen and no launcher activity. The generated `LaghuBrain` bridge exposes typed state access, exposed functions, serialization, restore, and reset to the host app. A `pub` function can take scalar parameters beside its state parameter, so a whole expression or search request can cross JNI once instead of once per character.

The launcher benchmark used this mode. Kotlin kept the launcher interface and Android integration. Laghu handled search ranking, index construction, calculator evaluation, schedule math, and backup decisions. Search was the clear win. Index build, calculator, and backup remained slower than Kotlin in the latest pair.

Laghu does not provide a widget-hosting launcher interface. Hosting other apps' widgets needs deep framework integration, and Kotlin is better suited to it. A Laghu logic core inside an existing launcher is proven territory.

## How it works

State uses structural sharing. A snapshot retains a root instead of copying the whole value. Unshared list appends and indexed assignments update in place; shared snapshots still path-copy, so a retained snapshot is never disturbed. Lists of records can use column storage when scans benefit, and the compiler can explain the layout it picked.

Functions are named and top-level. There are no closures. Collection operations take named pure functions, which keeps effects visible to the checker and makes diagnostics easier to read. Generics specialize at concrete call sites where possible. Dictionary passing remains a labelled fallback for a generic with no concrete call site.

Dependencies are vendored as source and counted against a declared cap. There is no package registry. If enough users need one, that can be reconsidered with real demand behind it.

The canvas renderer uses OpenGL ES and renders on change. Text shaping goes through Android Paint. A Material 3 Expressive preset is available for generated host controls, but it is a preset, not the Material library and not Compose. It has no dynamic colour or dark variant yet.

Minimum Android is API 29. The target is ARM64 only.

## Source size experiment

In a cold run on 2026-12-18, fresh model sessions wrote the same five unseen briefs. Laghu source came to 10,247 bytes in 5 files. Kotlin and Compose source came to 76,356 bytes in 33 files, a ratio of 7.45x. Laghu attempts took 4 to 8 checker runs per brief to get clean. Kotlin mostly passed first try.

A later Laghu-only run with the denser `llms.txt` reference produced 12,738 bytes in 5 files and took 6 checker runs across all five briefs. Against the first Kotlin figure, that is 5.99x. The Kotlin side was not re-run, both runs used the same model family, token counts were estimated from source characters, and completeness was judged from source rather than on a device. The method and limits are in [`evidence/TOKEN-COLD-RUN.md`](evidence/TOKEN-COLD-RUN.md) and [`evidence/TOKEN-COLD-RERUN.md`](evidence/TOKEN-COLD-RERUN.md). Quote the ratio with the iteration counts or not at all.

## Known ceilings

These limits are part of the design record, not fine print.

Generic `Set` and `Map` parameters are not built. `Result` and `Option` work in computation but cannot live in serializable state yet. Collections are limited to the shapes the checker can store and migrate. There are no closures or collection chaining.

Hot reload replaces native logic, not the host view tree. Text shaping belongs to the platform. String case folding uses Unicode simple folding for the covered ranges, and recomposition covers Hangul and Latin sequences. Other scripts remain a stated ceiling.

Battery saving is not claimed. Sixty-second drain scenarios each moved one gauge step, which cannot separate the implementations. A ten-minute unplugged run is still owed.

TV, car, gamepad, and foldable hardware have not had the same device proof as the phone. The browser example is a shell around GeckoView. Laghu owns the chrome, tabs, history, and budgets; Mozilla's engine renders pages. That APK is about 200MB, nearly all of it GeckoView, and browser scroll performance and session-state depth are not finished.

Play Billing and Firebase facades are not built. Accessibility declarations are checked and the host builds real platform views, but the result has not been audited by TalkBack users. Cross-platform and server use are refused. Accessibility services are refused. Keyboards are possible future territory, with nothing built or tested.

If one of those ceilings is the centre of your app, Laghu is the wrong tool today.

## Documentation and evidence

The [cookbook](docs/COOKBOOK.md) contains compiler-checked examples. [`llms.txt`](llms.txt) is the dense reference used by the source-size rerun. Error codes are listed in [`docs/ERROR-CODES.md`](docs/ERROR-CODES.md), and version rules are in [`docs/VERSIONING.md`](docs/VERSIONING.md).

The [`evidence/`](evidence/) folder holds saved Lab reports, benchmark notes, the defect log, and the source-size methods. It includes failed runs and the fixes that followed. If a number in this README stops matching the evidence, the evidence wins and the README is wrong.

Release history, including the failed 0.30.3 and 0.30.4 Lab runs and their causes, is in [`CHANGELOG.md`](CHANGELOG.md).

## Editor support

The VS Code extension in [`vscode-laghu/`](vscode-laghu/) highlights `.laghu` files, runs `laghu check --json` on open and save, shows repair suggestions, and provides a preview command. Set `laghu.compilerPath` if the compiler is not on your PATH.

## Licence

Laghu is available under the [MIT License](LICENSE).
