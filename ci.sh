#!/usr/bin/env bash
# Laghu CI gate. GitHub Actions runs this on every push to main;
# it also runs locally exactly as CI does.
#
#   ./ci.sh            cargo test + example tests + docs regen check
#   ./ci.sh --apk      additionally build the Lab dev APK
#
# Gates, in order, stopping at the first failure:
#   1. cargo test                     (compiler unit tests)
#   2. tests/run_tests.sh             (examples, negative E-codes,
#                                      ASan/UBSan generated-C
#                                      harnesses, Phase 2 property/
#                                      fuzz/snapshot/replay, Phase 6
#                                      seeded fuzz corpus)
#   3. docs regeneration check        (laghu docs into a temp dir;
#                                      committed docs/ must match
#                                      byte-for-byte)
#   4. optional Lab dev APK build     (build.sh; budgetCaps verdict
#                                      printed by build.sh)
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

echo "== ci 1/4 cargo test"
cargo test --release

echo "== ci 2/4 tests/run_tests.sh"
./tests/run_tests.sh

echo "== ci 3/4 docs regeneration check"
docs_tmp="$(mktemp -d)"
trap 'rm -rf "$docs_tmp"' EXIT
./target/release/laghu docs -o "$docs_tmp" >/dev/null
fail=0
for f in ERROR-CODES.md COOKBOOK.md VERSIONING.md; do
    if ! cmp -s "docs/$f" "$docs_tmp/$f"; then
        echo "FAIL docs/$f differs from fresh 'laghu docs' output — regenerate and commit the result" >&2
        diff -u "docs/$f" "$docs_tmp/$f" | head -n 60 >&2 || true
        fail=1
    else
        echo "ok   docs/$f matches generated output"
    fi
done
[ "$fail" -eq 0 ] || exit 1

echo "== ci 4/4 cookbook + llms.txt snippet verification"
python3 tests/verify_cookbook.py

if [ "${1:-}" = "--apk" ]; then
    echo "== ci optional Lab dev APK"
    LAGHU_DEV=1 ./build.sh examples/lab.laghu build/lab.apk
fi

echo "CI PASSED"
