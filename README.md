# Laghu

Laghu is a small language for Android apps. It compiles to native ARM64 code. There is no garbage collector in your app logic, and there is no borrow checker either.

Some numbers first, because they are the reason this exists. All of them were measured on a Pixel 10a, and the raw reports are in `evidence/`.

The UI-state workload we use as a gate (10,000 items, snapshot, mutate about 1%, diff, layout, 1,000 iterations) runs in 48.0ms in Laghu. Idiomatic Kotlin on ART took 348.1ms for the same work, so about 7.3x slower. A hand-optimised Kotlin version using a shallow snapshot and identity diff got to 46.4ms warm, which is parity. We are not claiming Kotlin can't be fast. The claim is narrower: in Laghu the fast shape is the default, and the compiler keeps you in it.

A hello-world APK is 62KB. The full conformance app, Laghu Lab, is 263KB. It has ten screens and tests its own claims on the device. The latest saved run, version 0.28.0, is 53 PASS and 0 FAIL. Earlier saved runs are in the evidence folder too, twelve reports in all, none with a FAIL.

The canvas renderer is ours, OpenGL ES, and it held 120.1fps with p99 frame time 8.35ms and zero jank in the frame test. A 10 second sustained run stayed at 120.0fps with thermal status 0 at both ends. Those are point samples from one phone, not a promise about yours.

Memory, matched app against matched app with the same screens and data: 92.6MB PSS at rest for Laghu, 94.6MB for Kotlin. During animation Laghu was 94.0MB after we fixed buffer pooling. Before that fix it was 142.7MB, and the defect log says so. We would rather show the bad number and the fix than quietly drop it.

Collections got a matched comparison too, same counts and checksums both sides. Adding 5,000 strings to a Set took 1.927ms in Laghu and a 2.0ms median in Kotlin's HashSet. That win is narrow, and it comes with structural sharing, which HashSet does not offer. The previous Laghu version took 81.3ms for the same adds because dedup was a linear scan. Map lookup over 10,000 entries averaged 1.19 probes per get, 0.921ms for 10,100 gets, checksum 149,985,000 on both sides. Generic records over 10,000 items checksum to 49,995,000 on both sides. Kotlin's erased generics were faster on that one workload, 0.8ms median against 3ms, and the report says so.

Source size: writing the same five small apps took 8,959 bytes of Laghu across 5 files and 30,100 bytes of Kotlin/Compose across 15 files. That is 3.36x. The same person wrote the briefs and both sides, so treat that as biased until a cold run exists. The protocol for a cold run is in the benchmarks folder. Nobody should quote the 3.36x without that caveat, including us. A cold run followed on 2026-12-18: ten fresh model sessions, five unseen briefs, Laghu contestants given only the cookbook, error codes, and hello example. Source written was 10,247 bytes in 5 files against 76,356 bytes in 33 files for Kotlin/Compose, about 7.5x. Laghu attempts took 4 to 8 checker runs to get clean where Kotlin mostly passed first try, because models know Kotlin from training and the Laghu cookbook is thin. Full method and limits are in `evidence/TOKEN-COLD-RUN.md`. Any battery claim stays labelled pending. Drain testing so far is 60 second scenarios that each moved one gauge step. A 10 minute plus run is owed before anyone says Laghu saves battery.

## Why

Android apps lose state in boring ways. Rotation. Process death. A permission revoked while the app was in the background. Work that outlives the screen that started it. None of this is exotic, and all of it ships.

Laghu tries to make those cases hard to write. App state is one serializable value. Saving it, restoring it after process death, and hot reloading new code into it are the same path, not three features. Permissions are capabilities you hold, not booleans you check and forget. Effects like network access, blocking, and waking the radio are inferred by the compiler, so a draw function that tries to do IO is a compile error with a name you can read.

Budgets are declared in the source and enforced. Memory caps, startup caps, APK size caps, wakeups per day, vendored dependency size. If a build goes over, the build fails and tells you which cap. A budget that only prints a warning is decoration.

The name is Sanskrit. Laghu means light, small, swift. In prosody a laghu is a light syllable. It seemed honest for a language whose hello world is 62KB.

## What it is for

Canvas-heavy apps first: emulators, media players, weather, game library frontends, small games. After that, single-purpose apps that care about size, startup, and battery. There is a working game library written in Laghu that scans a folder you grant it, reads names and metadata only, and launches a separate emulator app. There is a habit tracker. There is a browser shell around GeckoView, because browsers belong in the territory but a web engine does not. The engine stays Mozilla's. The chrome, tabs, history, and budgets are Laghu. That APK is 200MB, almost all of it GeckoView, and the README of that example says so plainly.

What Laghu is not for: launchers hosting widgets and accessibility services. Those need deep framework integration and Kotlin is better at it. Cross-platform is refused on purpose. So is server use. If you need those, use something else, we won't be offended. Keyboards are possible future territory. Nothing for them is built or tested yet, so treat that as a direction, not a feature.

## How it works

One file per screen. No XML, no Gradle, no manifest editing. The manifest is generated from the capabilities and effects your code actually uses. Checking a file takes milliseconds. A build is one command to a signed APK.

State uses structural sharing, so a snapshot is a retained root pointer, not a copy. Lists of records are stored as field columns, which the compiler picks; you can ask it to explain the layout and it will. Strings are copy-on-write with small strings inline. Generics exist and specialize by default: when a call site determines the type, the compiler clones the function for that type. Dictionary passing is the fallback for a generic whose type no call site determines, and it is labelled as such. Result and Option exist for computation, though they can't live in state yet. That is a known ceiling, listed below.

Dependencies are vendored. You copy the source into `vendor/`, the build counts it against your budget cap, and there is no registry to trust or to go down. If enough people use Laghu and ask for a registry, that conversation can happen then. Empty shelves help nobody.

Minimum Android is API 29. ARM64 only. MIT licence.

## Known ceilings

This list is part of the pitch, not fine print.

Generics cover scalar, String and record payloads, plus List over a type parameter when a call site determines the element type. Generic Set and Map parameters are not built. A generic with no concrete call site falls back to dictionary passing, which supports return, equality and passing on, and a mixed generic keeps those dictionary limits on its body. Set exists for String and Int state fields. Its contains, add and remove checks use a hashed index over the stored entries, and insertion order is kept. Map lookup uses the same index. The index holds up to four snapshots at a time, the first lookup on a snapshot builds it, and the load factor is capped at one half, so the index takes 4 bytes per slot of transient memory. Map keys are not interned; each entry caches its key hash instead. The depth work behind this (generic records, Set, hashed Map) has run on the Pixel, and so has the follow-up that hashed the Set and tuned the index. Version 0.28.0 is the saved report with 53 PASS. Set adds went from 81.3ms with linear dedup to 1.927ms hashed. Map probes per get went from 2.01 to 1.19. Collections work on state fields, and there are no closures. Hot reload replaces native logic, not the host view tree. Text shaping goes through the platform, it isn't ours. Energy drain at 60 seconds was one battery gauge step for every scenario, so we have instrumentation and no drain claim. A longer run is owed. TV, car, gamepad, and foldable hardware have not been tested. The browser spike measures startup and memory per tab; scroll performance and Gecko session-state serialization are not done.

If one of those ceilings is your whole app, Laghu is the wrong tool today.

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

The examples worth reading first are `hello.laghu`, then
`weather.laghu`, then `lab.laghu` if you want the conformance
app that tests the claims on a device.
