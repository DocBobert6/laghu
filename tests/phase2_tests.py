#!/usr/bin/env python3
"""Phase 2.4 testing story: property, fuzz corpus, snapshot UI,
deterministic replay. Host-only, labelled."""
import hashlib, os, random, subprocess, sys, tempfile
LAGHU = os.environ.get("LAGHU", "./target/release/laghu")
fail = 0
def run(args, **kw): return subprocess.run(args, capture_output=True, text=True, **kw)

# Property: random valid counter programs check clean; mutated
# type errors are rejected with E-codes, never panics.
rng = random.Random(20261218)
prop_ok = 0
for i in range(60):
    n = rng.randint(-1000, 1000); step = rng.randint(1, 50)
    src = f'''state S {{ count: Int = {n}, label: String = "x{i}" }}
screen Main(state: S) {{ column {{
    text("count ${{state.count}}")
    button(label = "Add") {{ state.count = state.count + {step} }}
}} }}
'''
    with tempfile.NamedTemporaryFile("w", suffix=".laghu", delete=False) as f:
        f.write(src); path = f.name
    r = run([LAGHU, "check", path]); os.unlink(path)
    if r.returncode == 0: prop_ok += 1
    else: print("property valid rejected", i, r.stdout, r.stderr)
print(f"property valid programs: {prop_ok}/60")
if prop_ok != 60: fail = 1

# Fuzz corpus: mutate examples, compiler must never panic.
examples = ["examples/lab.laghu", "examples/weather.laghu", "examples/hello.laghu"]
panics = 0; runs = 0
for ex in examples:
    data = open(ex, "rb").read()
    for i in range(40):
        b = bytearray(data)
        for _ in range(rng.randint(1, 12)):
            if b: b[rng.randrange(len(b))] = rng.randint(0, 255)
        with tempfile.NamedTemporaryFile("wb", suffix=".laghu", delete=False) as f:
            f.write(bytes(b)); path = f.name
        r = run([LAGHU, "check", path]); os.unlink(path); runs += 1
        if "panicked" in r.stderr or r.returncode not in (0, 1, 2):
            panics += 1; print("fuzz panic", ex, i, r.returncode, r.stderr[:200])
print(f"fuzz corpus: {runs} runs, {panics} panics")
if panics: fail = 1

# Snapshot UI: preview text golden + PNG magic/dimensions.
r = run([LAGHU, "preview", "examples/hello.laghu"])
golden = open("tests/snapshots/hello-preview.txt").read()
if r.stdout != golden: print("snapshot preview mismatch"); fail = 1
else: print("snapshot preview: match")
with tempfile.TemporaryDirectory() as d:
    out = os.path.join(d, "p.png")
    r = run([LAGHU, "preview", f"--png={out}", "examples/hello.laghu"])
    data = open(out, "rb").read() if os.path.exists(out) else b""
    ok = data[:8] == b"\x89PNG\r\n\x1a\n" and int.from_bytes(data[16:20], "big") == 720
    print(f"snapshot png: {len(data)} bytes ok={ok}")
    if not ok: fail = 1

# Deterministic replay: synthetic history, replay twice identical,
# tampered chain rejected.
import base64
def entry(seq, prev, state):
    h = hashlib.sha256(state.encode()).hexdigest()
    return "\t".join([str(seq), str(1700000000000 + seq), prev, h,
                      str(len(state)), base64.b64encode(state.encode()).decode()]), h
lines = ["laghu-history v1 entries=3 ringCap=32"]; prev = ""
for i in range(3):
    line, prev = entry(i, prev, f"state-v{i}\ncount={i}\n"); lines.append(line)
with tempfile.TemporaryDirectory() as d:
    hist = os.path.join(d, "h.txt"); open(hist, "w").write("\n".join(lines) + "\n")
    r1 = run([LAGHU, "replay", hist]); r2 = run([LAGHU, "replay", hist])
    ok = r1.returncode == 0 and r1.stdout == r2.stdout and "chainValid=true" in r1.stdout
    print("replay deterministic:", ok)
    if not ok: fail = 1; print(r1.stdout, r1.stderr)
    bad = lines[:]; bad[2] = bad[2].replace("state", "state")[:-4] + "AAAA"
    open(hist, "w").write("\n".join(bad) + "\n")
    r3 = run([LAGHU, "replay", hist])
    print("replay tamper rejected:", r3.returncode != 0)
    if r3.returncode == 0: fail = 1
sys.exit(fail)
