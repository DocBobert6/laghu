#!/usr/bin/env python3
"""Phase 6.1 compiler fuzz corpus (0.26.0): deterministic, seeded
mutations and truncations of every top-level example, asserting the
compiler never panics and never hangs.

Contract per run: exit code in {0, 1, 2} (clean / diagnostics /
usage-or-IO error), no "panicked" on stderr, finishes inside the
per-run timeout. A mutated program that still checks clean is fine;
a diagnostic is fine; a panic, a crash signal, or a hang is a
failure. Seed and mutation schedule are fixed, so a failure
reproduces byte-for-byte: the failing case prints example, kind,
index, and the mutated bytes are reproducible from the seed.

This expands the Phase 2.4 fuzz slice in phase2_tests.py (3
examples x 40 byte mutations, check only) to: all examples,
truncations, deletions, insertions, token-level swaps, and a
rotation across check / fmt --check / preview / context so the
other front-end entry points are fuzzed too, not just check.
Host-only, labelled; no device claim.
"""
import glob
import os
import random
import subprocess
import sys
import tempfile

LAGHU = os.environ.get("LAGHU", "./target/release/laghu")
SEED = 20261218
TIMEOUT_S = 10
rng = random.Random(SEED)

examples = sorted(glob.glob("examples/*.laghu"))
assert examples, "no examples found (run from prototype root)"

INSERTS = [
    b"{", b"}", b'"', b"state", b"screen", b"->", b"List<", b">",
    b"${state.", b"budget {", b"@specialize", b"\x00", b"\xff\xfe",
    b"when ", b"else", b"999999999999999999999999", b"1e999",
    b"//", b"/*", b"\\", b"\n\n\n", b"a" * 4096,
]
COMMANDS = [
    ["check"],
    ["check", "--json"],
    ["fmt", "--check"],
    ["preview"],
    ["context"],
]


def mutate(data: bytes, kind: int) -> bytes:
    b = bytearray(data)
    if not b:
        return bytes(b)
    if kind == 0:  # random byte flips
        for _ in range(rng.randint(1, 16)):
            b[rng.randrange(len(b))] = rng.randint(0, 255)
    elif kind == 1:  # truncation at a seeded fraction
        cut = rng.randrange(len(b) + 1)
        b = b[:cut]
    elif kind == 2:  # delete a seeded span
        start = rng.randrange(len(b))
        end = min(len(b), start + rng.randint(1, 512))
        del b[start:end]
    elif kind == 3:  # insert hostile fragments
        for _ in range(rng.randint(1, 4)):
            frag = rng.choice(INSERTS)
            at = rng.randrange(len(b) + 1)
            b[at:at] = frag
    elif kind == 4:  # duplicate a seeded span elsewhere
        start = rng.randrange(len(b))
        end = min(len(b), start + rng.randint(1, 256))
        at = rng.randrange(len(b) + 1)
        b[at:at] = b[start:end]
    else:  # token-ish swap: shuffle seeded lines
        lines = bytes(b).split(b"\n")
        for _ in range(rng.randint(1, 8)):
            if len(lines) > 1:
                i, j = rng.randrange(len(lines)), rng.randrange(len(lines))
                lines[i], lines[j] = lines[j], lines[i]
        b = bytearray(b"\n".join(lines))
    return bytes(b)


runs = 0
failures = 0
clean = 0
diagnosed = 0

# Deterministic truncations of the largest example at every
# power-of-two-ish boundary plus seeded cuts: parser EOF handling
# is where fuzzers usually find panics.
for ex in examples:
    data = open(ex, "rb").read()
    cases = []
    # 24 seeded mutations per example, kinds cycling 0..5.
    for i in range(24):
        cases.append((f"mutate-{i % 6}", mutate(data, i % 6)))
    # 8 truncations per example at fixed fractions.
    for frac in (0.0, 0.01, 0.1, 0.25, 0.5, 0.75, 0.9, 0.99):
        cases.append((f"truncate-{frac}", data[: int(len(data) * frac)]))
    for idx, (kind, blob) in enumerate(cases):
        cmd = COMMANDS[(runs) % len(COMMANDS)]
        with tempfile.NamedTemporaryFile(
            "wb", suffix=".laghu", delete=False
        ) as f:
            f.write(blob)
            path = f.name
        try:
            r = subprocess.run(
                [LAGHU] + cmd + [path],
                capture_output=True,
                text=True,
                timeout=TIMEOUT_S,
            )
            runs += 1
            if r.returncode == 0:
                clean += 1
            elif r.returncode in (1, 2):
                diagnosed += 1
            if "panicked" in r.stderr or r.returncode not in (0, 1, 2):
                failures += 1
                print(
                    f"FAIL fuzz {ex} {kind} case={idx} cmd={cmd} "
                    f"rc={r.returncode} stderr={r.stderr[:300]!r}"
                )
        except subprocess.TimeoutExpired:
            runs += 1
            failures += 1
            print(f"FAIL fuzz HANG {ex} {kind} case={idx} cmd={cmd} "
                  f">{TIMEOUT_S}s")
        finally:
            os.unlink(path)

print(
    f"phase6 fuzz corpus: {runs} runs over {len(examples)} examples "
    f"(seed={SEED}), {clean} clean, {diagnosed} diagnosed, "
    f"{failures} panics/hangs"
)
sys.exit(1 if failures else 0)
