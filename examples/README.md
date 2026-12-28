# Examples

The examples fall into four groups. Complete apps declare screens and build APKs. The brain example builds a library for a Kotlin or Compose host. The browser example is a Laghu shell around GeckoView. Negative examples must fail checking with the named error code.

## Complete apps

- [`hello.laghu`](hello.laghu) is the smallest complete app. Start here.
- [`weather.laghu`](weather.laghu) is the early weather bench. It exercises state, fetching, widgets, and background refresh. It is a regression example, not a current weather product.
- [`tracker.laghu`](tracker.laghu) is a small habit tracker with persisted entries.
- [`library.laghu`](library.laghu) scans a folder granted through the Storage Access Framework, stores names and metadata only, and launches a separate emulator app. It does not read game file bytes.
- [`crt.laghu`](crt.laghu) exercises the canvas renderer and shader controls.
- [`material.laghu`](material.laghu) shows the Material preset. The preset styles generated host controls. It is not the Material library and it is not Compose.
- [`matched.laghu`](matched.laghu) is the Laghu side of the matched memory comparison.
- [`channel3l/channel3l.laghu`](channel3l/channel3l.laghu) and [`extframe/extframe.laghu`](extframe/extframe.laghu) are larger integration examples used by CI workflows.

## Embedded brain

- [`brain.laghu`](brain.laghu) declares brain mode with no screen. It shows enum state, a transient field, arena list scratch space, and a one-crossing exposed function. The generated bridge is meant to be called from a Kotlin or Compose host.

## Browser shell

- [`browser.laghu`](browser.laghu) keeps chrome, tabs, address, and history in Laghu state while GeckoView renders pages. Laghu does not contain a web engine. The resulting APK is about 200MB because it carries GeckoView.

## Conformance Lab

- [`lab.laghu`](lab.laghu) is Laghu Lab, the on-device conformance app. It tests state, rendering, effects, Android correctness, concurrency, memory and layout, interop, and toolchain claims, then saves a report that can be compared with the reports in [`../evidence/reports/`](../evidence/reports/).

## Modules and vendoring

- [`modules/labmath.laghu`](modules/labmath.laghu) shows the public surface of a module.
- [`modules/cycle-a.laghu`](modules/cycle-a.laghu) and [`modules/cycle-b.laghu`](modules/cycle-b.laghu) form an import cycle that must be rejected.
- [`vendor/bigvendor.laghu`](vendor/bigvendor.laghu) supports the vendored dependency cap tests.

## Negative examples

Files named `bad-*.laghu` are complete programs that the compiler must reject. They cover labels, touch targets, capabilities, budgets, draw purity, collection shapes, generic limits, facade declarations, import rules, theme declarations, event shapes, typed seams, contrast, and other named diagnostics. The test suite checks the expected error code for each one.
