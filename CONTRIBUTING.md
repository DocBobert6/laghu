# Contributing

Laghu is pre-1.0 and maintained by one person. Small, well-evidenced changes are welcome. Large language-surface changes need an issue first so the design cost is visible before code is written.

## Before you start

Read the README ceilings and the relevant cookbook section. Laghu is Android-only and ARM64-only. Cross-platform support, server use, accessibility services, a Laghu web engine, and a widget-hosting launcher interface are outside the project boundary.

An embedded Laghu brain inside a Kotlin or Compose app is inside the boundary. So are complete Laghu apps where canvas work, state handling, size, and budgets carry the design.

## Evidence standard

Claims need evidence at the level they are made.

- Host tests prove host behaviour.
- CI proves the committed tree builds and passes the automated gate.
- Device claims need a device report or a recorded device verdict.
- Performance claims need the workload, device, date, version, and comparison shape.
- A PASS line must gate on the equality, checksum, or condition it claims.
- Silent truncation, silent fallback, and silent coercion are defects.

If a benchmark loses, say so in the pull request. A slower result with a correct checksum is useful evidence. A faster result with a changed workload is not.

## Local checks

Build the compiler and run the full gate:

```sh
cargo build --release
./ci.sh
```

`ci.sh` runs Cargo tests, example and negative-example tests, generated C sanitizer harnesses, the seeded fuzz corpus, documentation regeneration checks, and cookbook snippet verification.

Documentation in `docs/` is generated from `src/docs.rs`. Edit the generator, regenerate with `./target/release/laghu docs -o docs`, and commit the result. Snippets in the cookbook and `llms.txt` are compiler-checked.

## Changes that need extra care

- State schema changes must migrate by field name and type or be labelled as breaking.
- Diagnostic codes are stable once shipped. Append new codes. Do not renumber or reuse retired codes.
- Budget cap increases must be deliberate and labelled. Do not move a compiler default to make a build pass.
- Generated host, native C, and manifest changes are one versioned unit.
- Signing changes must preserve install-over identity or state plainly that they do not.
- Public numbers in the README must match the evidence folder.

## Pull requests

Keep each pull request to one change. Include the test output, the device evidence when a device claim is made, and the known ceiling when a feature is partial. If a change fixes a defect, add a regression test that would have caught it.
