#!/usr/bin/env python3
"""Verify every Laghu snippet in docs/COOKBOOK.md and llms.txt.

Fence conventions (the only ones allowed for Laghu code in those files):
  ```laghu                     complete program; `laghu check` must pass
  ```laghu-fail E####          complete program; check must fail naming E####
  ```laghu file=<relpath>      written into a shared temp tree (modules,
                               bundled extern sources); not checked alone
  ```laghu file=<relpath> check
                               written into the shared tree, then checked
                               (all file= blocks above it in the same
                               document are already in place)
Any other fence language (sh, text, ...) is illustrative and not checked;
keep Laghu code out of those. Exits non-zero on the first mismatch class
and prints a count summary either way.
"""
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LAGHU = ROOT / "target" / "release" / "laghu"
DOCS = [ROOT / "docs" / "COOKBOOK.md", ROOT / "llms.txt"]
FENCE = re.compile(r"^```(\S+)([^\n]*)\n(.*?)^```$", re.M | re.S)


def run_check(path):
    r = subprocess.run([str(LAGHU), "check", str(path)],
                       capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def main():
    if not LAGHU.exists():
        print(f"FAIL compiler not built: {LAGHU} (cargo build --release)")
        return 1
    passed = failed_expected = files_written = 0
    failures = []
    for doc in DOCS:
        if not doc.exists():
            failures.append(f"{doc}: missing")
            continue
        text = doc.read_text()
        with tempfile.TemporaryDirectory() as td:
            tree = Path(td)
            for i, m in enumerate(FENCE.finditer(text)):
                lang, rest, body = m.group(1), m.group(2).strip(), m.group(3)
                where = f"{doc.name} block {i + 1}"
                if lang == "laghu-fail":
                    code = rest.split()[0] if rest else ""
                    p = tree / f"fail{i}.laghu"
                    p.write_text(body)
                    rc, out = run_check(p)
                    if rc == 0:
                        failures.append(f"{where}: expected {code}, checked clean")
                    elif code not in out:
                        failures.append(f"{where}: expected {code}, got:\n{out.strip()}")
                    else:
                        failed_expected += 1
                elif lang == "laghu":
                    file_arg = next((t[5:] for t in rest.split()
                                     if t.startswith("file=")), None)
                    if file_arg:
                        p = tree / file_arg
                        p.parent.mkdir(parents=True, exist_ok=True)
                        p.write_text(body)
                        files_written += 1
                        if "check" not in rest.split():
                            continue
                    else:
                        p = tree / f"ok{i}.laghu"
                        p.write_text(body)
                    rc, out = run_check(p)
                    if rc != 0:
                        failures.append(f"{where}: expected clean check, got:\n{out.strip()}")
                    else:
                        passed += 1
                elif "file=" in rest:  # bundled non-Laghu source (e.g. C)
                    file_arg = next(t[5:] for t in rest.split()
                                    if t.startswith("file="))
                    p = tree / file_arg
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_text(body)
                    files_written += 1
    total = passed + failed_expected
    print(f"cookbook snippets: {passed} checked clean, "
          f"{failed_expected} failed with the named E-code, "
          f"{files_written} support files written, {total} verified total")
    for f in failures:
        print("FAIL", f)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
