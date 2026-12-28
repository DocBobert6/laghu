# Laghu — Spec §14.2 Decisions Closure (Phase 6.2)

Written 2026-12-18, Laghu 0.26.0/code44, closing Spec §14.2 items
2–10 with evidence from Phases 0–5 instead of in the abstract
(REMAINDER-PLAN Phase 6.2). Item 1 (name) was resolved 2026-12-17.
Evidence sources: `AUDIT-PRE-PHASE6.md`, saved Lab reports
(29/36/43/39/42/54/49 PASS, FAIL=0 in every saved report),
`benchmarks/DEVICE-RESULTS.md`, prototype README/CHECKLIST.

Each item is marked:

- **DECIDED-BY-EVIDENCE** — the built, device-proven system already
  embodies the decision; reopening it would contradict measured
  results. Recorded here so it stops being an open question.
- **ROBERT-DECISION-NEEDED** — evidence informs a recommendation,
  but the choice is the maintainer's (legal, public, or scope-expanding)
  and nothing here adopts it. No filing, repo, licence adoption,
  or publication follows from this document.

---

## 2. Syntax details — DECIDED-BY-EVIDENCE

**Recommendation (adopted in the built language):** keywords for
the pillar concepts (`screen`, `state`, `budget`, `background`,
`notification`, `facade`, `canvas`), attributes only for layout
pins and specialization (`@layout(...)`, `@specialize`), effects
declared as `effects [io, wakesRadio]` at facade/boundary
declarations and inferred everywhere else, string templates as
`"${state.field}"`, unit literals as `48.dp`.

**Evidence:** the whole corpus — Lab (8 sections), Library,
Tracker, Browser, CRT, weather — is written in exactly this
syntax and device-proven through 0.25.4; the vibe surface proxy
(4.7x smaller than Kotlin/Compose equivalents) and the
bias-labelled model run (3.36x) were both measured on this syntax.
Effect annotation creep (the §14.1 risk) did not materialise:
annotations appear only at boundaries in every shipped example.
Changing keyword/attribute assignment now would invalidate the
corpus, the diagnostics gallery (83 E-codes), and the token
measurements for no measured gain.

## 3. Renderer — DECIDED-BY-EVIDENCE

**Recommendation (supersedes the spec's Skia-for-v1 lean):** own
GLES pipeline (GLES3-capable context, ES2-shader subset) behind
the display-list interface, HWUI/Android Canvas retained as the
labelled `renderer = "hwui"` fallback/A-B. Vulkan and Skia
rejected for v1.

**Evidence:** Phase 5 spike decision recorded in README 0.25.0 —
Skia's multi-MB native bulk contradicts declared size budgets
(Lab APK cap 512KB; hello 62–74KB); Vulkan's driver variance and
sync complexity are large multiples of the GLES path at
display-list scale (hundreds of commands, one surface). Device:
Frame PASS 120.1fps, p99 8.35ms, zero jank on Mali-G715;
CRT scanlines/aperture/vignette/curvature all visible to the maintainer's
eye at 0.25.4 after the shader-precision fix. Labelled ceilings
that remain: platform text shaping (glyph atlas), full redraw
instead of scissored damage (damage is a measured statistic),
thermal sustained verdict not yet device-run. Revisit only if a
target app's frame/power numbers demand it — measured, not
speculative.

## 4. Generics strategy — DECIDED-BY-EVIDENCE

**Recommendation (adopted):** dictionary-passing as the general
model with `@specialize` as the escape hatch, exactly as spec
§3.6 proposed — with the honest narrowing the build proved:
stored generic collections (`List<T>`, `Map<String, Int/String>`)
are implemented via `@specialize` clones and persistent-vector
entries; dictionary-passing `List<T>`/`Map<K,V>` as values is a
labelled ceiling, diagnostic **E3402**, not a silent slow path.

**Evidence:** Phase 4 report 54 PASS and consolidation report
49 PASS device-proven: `labListFirst`/`labListCount` clones over
stored lists share snapshots; Map set/get/remove/count with
structural sharing and serialize/restore round-trip PASS.
The dictionary-passing performance risk (§14.1) is contained by
making the fast shape the stored shape and the general shape an
explicit error until a real app demands it. Monomorphization-
everywhere was not needed: no shipped example hit a case where
specialization clones were insufficient. Ceilings labelled:
Result/Option not state-serializable, `Set` E3101, map `get`
linear scan.

## 5. Licensing — ROBERT-DECISION-NEEDED

**Recommendation:** permissive, MIT-style, for compiler and
runtime (draft at `prototype/LICENSE-DRAFT.md`, labelled DRAFT —
NOT FILED, NOT ADOPTED). Apache-2.0 is the alternative if the maintainer
wants the explicit patent grant; it is longer and its NOTICE
mechanics are ceremony a one-maintainer project does not need
yet. Copyleft is not recommended: spec §14.2's own reasoning
holds — adoption by even a handful of canvas-app developers is
worth more than leverage, and the maintainer's own apps must never be
encumbered.

**Evidence:** zero external crates in the compiler (dependency
discipline), so there is no upstream licence stack forcing a
choice; generated host code in user APKs must be unencumbered or
the size/adoption story dies. **What the maintainer decides:** MIT vs
Apache-2.0 (or other), copyright holder line, and when — adoption
only alongside the attorney trademark search and any repo
decision (Phase 6.3, explicit word only). Nothing is licensed by
this document or the draft.

## 6. Exclusivity index check — DECIDED-BY-EVIDENCE

**Recommendation (adopted):** structural, compile-time
exclusivity checking at the call site (spec §3.2 as built), with
runtime-checked distinct indices only where the checker cannot
see structure — and those cases surface as diagnostics or
labelled ceilings, never silent aliasing.

**Evidence:** the checker-depth slice (Phase 1.3) plus arena/
handle rules (E1801–E1804) device-proven across Lab Memory/
Interop sections; no aliasing defect has appeared in any saved
report or device verdict through 0.25.4, and the defect history
in the audit (JNI race, CRT encoding, migration probes) contains
no exclusivity failure. The spec's fallback (runtime check in
debug, programmer responsibility in release) was not needed:
compile-time structure covered the corpus. Revisit if a real app
produces a case the structural check rejects wrongly — that
program becomes the evidence.

## 7. State migration strictness — DECIDED-BY-EVIDENCE

**Recommendation (adopted, with one honest softening):**
migration by field name+type is automatic and total for the
shapes the language allows — added=default, removed=dropped,
type-changed=reset that field only — so "missing migration"
cannot occur silently; the strictness lives in labelling:
schema changes that reset a field are visible in descriptor/
migration verdicts and must be labelled in release notes
(docs/VERSIONING.md). A hard release-build failure mode is not
adopted: it would block the upgrade path migration exists to
protect.

**Evidence:** Phase 1.1 migration device-proven (report 36 PASS;
labMigration/labMigrationType/labMigrationNav verdicts, probe
fields enforced by E1404); hot reload with state preserved
(Phase 2.1, probe state hash identical) and Tracker persistence
through process death both ride the same descriptor migration.
The original footgun — schema change resets everything — is
gone; what remains (a type-changed field resets) is per-field,
labelled, and tested. Spec §7.4's build-failure default is
recorded as superseded by this evidence.

## 8. Minimum Android version — ROBERT-DECISION-NEEDED (raise)

**Current fact:** minSdk 29, targetSdk 35, in every generated
manifest; device-proven on the maintainer's Pixel 10a. API 29 is already
the spec's recommended floor and the build embodies it
(permission-at-use, background model, media-store insert with no
permission all assume it).

**Recommendation:** keep API 29 floor for v1; do not lower to 26
(every legacy level is facade surface forever, and nothing in
Phases 0–5 needed it). Raising the floor (31+/33+/35) is
**the maintainer's decision**: it trades reach for a smaller facade
(predictive back, notification permission, photo picker become
unconditional), and only matters when there are users on old
devices — which is a launch question, not an engineering one.
No raise is made by this document; the manifest stays 29/35.

## 9. ABI set — ROBERT-DECISION-NEEDED (expansion)

**Current fact:** arm64-v8a only. Every APK, native lib, budget
cap, and device verdict in Phases 0–5 is ARM64; build.sh compiles
`aarch64-linux-android29-clang` and packages `lib/arm64-v8a/`
only. The one exception proves the rule: the GeckoView browser
spike pinned the arm64 AAR explicitly.

**Recommendation:** arm64-only for v1, as spec §14.2 proposed.
x86_64 only if emulator-based testing becomes a real workflow
(it is not today — device proof is on real hardware by design);
armeabi-v7a only if a real app demands 32-bit hardware.
**Expansion is the maintainer's decision** because each ABI multiplies
build, size-budget, and device-verification surface; nothing
here adds one.

## 10. Package registry — ROBERT-DECISION-NEEDED

**Recommendation:** vendored-source-only indefinitely until third
parties exist; do not build registry infrastructure for
hypothetical users. The vendoring discipline already works:
transitive vendored bytes counted, `vendoredCapKb` enforced
(E2404), GeckoView + 46 pinned deps recorded in
`geckoview-deps.txt` with exact versions.

**Evidence:** Phases 3–4 modules/packages (multi-file apps,
vendored deps with transitive counts and cold-build budgets)
device-proven without any registry; the browser spike's pinned-
deps record is the model. **What the maintainer decides:** if/when a
registry ever exists, its hosting, naming, and trust model —
only on explicit word, alongside licence/repo decisions
(Phase 6.3). No registry, repo, or publication is created here.

---

## Summary

| §14.2 item | Decision | Status |
|---|---|---|
| 2 Syntax | Keywords for pillars, attributes for pins/specialize, inferred effects | DECIDED-BY-EVIDENCE |
| 3 Renderer | Own GLES pipeline, HWUI labelled fallback; Skia/Vulkan rejected for v1 | DECIDED-BY-EVIDENCE |
| 4 Generics | Dictionary-passing model, `@specialize` stored collections, E3402 ceiling | DECIDED-BY-EVIDENCE |
| 5 Licensing | Permissive MIT-style draft prepared | ROBERT-DECISION-NEEDED |
| 6 Exclusivity | Structural compile-time check; no silent aliasing | DECIDED-BY-EVIDENCE |
| 7 Migration strictness | Automatic name+type migration, labelled resets; no build-failure mode | DECIDED-BY-EVIDENCE |
| 8 Min Android | API 29 floor kept (target 35); any raise is the maintainer's call | ROBERT-DECISION-NEEDED (raise) |
| 9 ABI set | arm64-v8a only; any expansion is the maintainer's call | ROBERT-DECISION-NEEDED (expansion) |
| 10 Registry | Vendored-source-only; registry only if third parties exist | ROBERT-DECISION-NEEDED |

Still gating any public launch (Phase 6.3, the maintainer's explicit
word): attorney full trademark search, licence adoption, repo
creation, cold-contestant vibe benchmark before any public token
claim, longer drain runs before any drain claim.

Addendum, 2026-12-18: the maintainer decided the open items. MIT licence adopted. Private repository created, public later. Register screen stands as the trademark basis. Vendored dependencies only, registry if demand appears. ARM64 and API 29 stay. Thermal verdict has since run. Generics now specialize by default, Set exists with a hashed index, and Map lookup is hashed; the ceilings in the README are the current list.

Addendum, 2026-12-27: the public repository now carries the plain MIT License with copyright holder DocBobert6. The old draft licence text was removed from the repository root. The register screen remains the recorded name basis; it is not an attorney opinion. Current positioning covers complete Laghu apps and embedded Laghu brains inside Kotlin or Compose hosts. A widget-hosting launcher interface remains refused, while a Laghu logic core inside an existing launcher is proven territory.

