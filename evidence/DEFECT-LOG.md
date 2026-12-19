# Defect log

Every defect found on device, what caused it, and what guards it now. Kept because a project that only shows green runs is asking you to trust it. This one would rather show its work.

State migration greeting: installing one example over another restored saved state into the wrong schema, so a temperature landed where a name belonged. Fixed with a schema fingerprint and descriptor migration. Regression tests cover both install directions.

Binder parcel crash: full serialized state was put in a Bundle. With 10,000 items retained, opening a file picker parcelled about 853KB and the app died. State now lives in a private file, extras carry markers only, and a grep regression guards it.

Hot reload silent death: the picked native bundle was written mode 0600, no execute bit, so loading it failed inside class init and the reload process died without a message. Bundle is mode 0700 now, load errors are labelled verdicts, never silent.

JNI race segfault: host threads called native code concurrently and a list clear freed strings while serialization was reading them. Every JNI entry point holds a recursive mutex now. An ASan harness reproduces the original shape.

Missing native symbol: a host declaration existed without a generated C definition for some apps, crashing at the end of a memory test. A declared-versus-defined audit runs for every example app.

GeckoView launch crash: the browser merged the engine classes without its AndroidX and other runtime dependencies. Dependencies are pinned with hashes, merged properly, and a dex audit checks 2,121 references with zero missing.

Verdict lines showing wrong text: multi-line strings in state shifted later fields on restore, so some verdict lines displayed layout text. Strings are escaped on serialize now, with a binding distinctness audit.

CRT black canvas: scissored partial redraw on a double-buffered surface erased the scene once animation ticked every vsync. Damage is a measured statistic now, frames redraw in full, shader failures fall back with a label.

CRT toggles doing nothing, twice. First a C precedence trap made every toggle contribute 1 instead of its bit. Then a shader precision mismatch stopped the CRT program linking, so the fallback drew. Both fixed, both regression-asserted, and the bench shows its flag state on screen so a no-op toggle cannot hide.

Fuzz find: the first fuzz corpus run found 52 panics in the formatter on leading close braces. Fixed, corpus is 2,624 runs with zero panics now.

Diagnostics that misreported: early Lab verdicts borrowed another test's result, counted their own bookkeeping in idle windows, and claimed equal work for unequal sums. Each was treated as a defect, fixed, and gated on the equality it claimed. A test that reports a result it has not earned is worse than no test.
