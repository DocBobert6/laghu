#!/usr/bin/env python3
"""Host benchmark, 0.30.3 shapes (index + calculator).

Shapes mirror the openLauncher fork workloads that stayed slow on
0.30.1: index build/ranking over resident records+scores, and
calculator evaluation. Host numbers only, labelled: direct C calls,
no JNI crossing timed. The seam win is counted, not timed: old
calculator shape crossed once per codepoint plus evaluate plus
get-value; the exposed scalar-parameter shape crosses once.

Correctness is asserted (checksums, copied-node deltas, snapshot
isolation); timings are printed, never gated (shared host noise).
"""
import subprocess, sys, tempfile, pathlib, os

LAGHU = sys.argv[1] if len(sys.argv) > 1 else "./target/release/laghu"
SRC = r'''
app "Bench0303" package "app.laghu.bench0303" version "0.30.3" code 55
brain
record App { id: Int = 0, title: String = "", value: Int = 0 }
state S {
    apps: List<App> = [],
    scores: List<Int> = [],
    codes: List<Int> = [],
    calcValue: F64 = 0.0
}
fun rankByScore(state: S, a: App, b: App) -> Int {
    return state.scores[b.id] - state.scores[a.id]
}
fun buildIndex(inout state: S) {
    state.apps = []
    state.scores = []
    var i = 0
    while (i < 500) {
        state.scores.append((i * 2654435761) % 100000)
        state.apps.append(App(id = i, title = "app", value = i))
        i = i + 1
    }
}
fun benchIndexSort(inout state: S) -> Int {
    buildIndex(state)
    state.apps.sortWith(rankByScore)
    var sum = 0
    var i = 0
    while (i < 500) { sum = sum + state.apps[i].id * (i + 1); i = i + 1 }
    return sum
}
fun benchIndexSelection(inout state: S) -> Int {
    buildIndex(state)
    var i = 0
    while (i < 500) {
        var best = i
        var j = i + 1
        while (j < 500) {
            if (state.scores[state.apps[j].id] > state.scores[state.apps[best].id]) { best = j }
            j = j + 1
        }
        if (best != i) {
            val tmp = state.apps[i]
            state.apps[i] = state.apps[best]
            state.apps[best] = tmp
        }
        i = i + 1
    }
    var sum = 0
    var k = 0
    while (k < 500) { sum = sum + state.apps[k].id * (k + 1); k = k + 1 }
    return sum
}
pub fun evaluateCalc(inout state: S, expr: String) -> F64 {
    var total = 0.0
    var start = 0
    var i = 0
    val n = codepointCount(expr)
    while (i <= n) {
        if (i == n || codepointAt(expr, i) == 43) {
            total = total + parseF64Or(substring(expr, start, i - start), 0.0)
            start = i + 1
        }
        i = i + 1
    }
    state.calcValue = total
    return total
}
'''
HARNESS = r'''
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <string.h>
#include <time.h>
#include LAGHU_NATIVE_C
static double now_ms(void) { struct timespec ts; clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * 1000.0 + ts.tv_nsec / 1e6; }
int main(void) {
    int fails = 0;
    /* in-place proof: unshared indexed writes copy zero nodes;
       a retained snapshot forces path-copy and stays unchanged. */
    laghu_benchIndexSort(&g_state);
    long long copied0 = g_pv_copied_nodes;
    for (int i = 0; i < 10000; i++) {
        App* c = laghu_rec_app_clone(LaghuPVApp_get(&g_state.apps, i % 500));
        c->value = i;
        LaghuPVApp_set(&g_state.apps, i % 500, c);
    }
    long long copied_unshared = g_pv_copied_nodes - copied0;
    if (copied_unshared != 0) { printf("FAIL unshared copied=%lld\n", copied_unshared); fails++; }
    LaghuPVApp snap = g_state.apps; LaghuPVApp_retain(&snap);
    long long snap_value = LaghuPVApp_get(&snap, 0)->value;
    copied0 = g_pv_copied_nodes;
    { App* c = laghu_rec_app_clone(LaghuPVApp_get(&g_state.apps, 0)); c->value = -777;
      LaghuPVApp_set(&g_state.apps, 0, c); }
    long long copied_shared = g_pv_copied_nodes - copied0;
    if (copied_shared == 0) { printf("FAIL shared copied=0\n"); fails++; }
    if (LaghuPVApp_get(&snap, 0)->value != snap_value) { printf("FAIL snapshot mutated\n"); fails++; }
    LaghuPVApp_release(&snap);

    double t0 = now_ms(); long long sum_sort = 0;
    for (int i = 0; i < 200; i++) sum_sort += laghu_benchIndexSort(&g_state);
    double sort_ms = now_ms() - t0;
    t0 = now_ms(); long long sum_sel = 0;
    for (int i = 0; i < 200; i++) sum_sel += laghu_benchIndexSelection(&g_state);
    double sel_ms = now_ms() - t0;
    if (sum_sort != sum_sel) { printf("FAIL index checksum sort=%lld sel=%lld\n", sum_sort, sum_sel); fails++; }
    printf("bench0303 host index500 sortWithState=%.2fms/200 selectionAssign=%.2fms/200 checksum=%lld copiedUnshared=%lld copiedShared=%lld\n",
           sort_ms, sel_ms, sum_sort, copied_unshared, copied_shared);

    const char* expr = "12.5+3.25+7+100.125+0.5";
    t0 = now_ms(); double acc = 0;
    for (int i = 0; i < 20000; i++) acc += laghu_evaluateCalc(&g_state, expr);
    double calc_ms = now_ms() - t0;
    if (acc < 2467500.0 - 1 || acc > 2467500.0 + 1) { printf("FAIL calc acc=%f\n", acc); fails++; }
    printf("bench0303 host calc=%.2fms/20000 acc=%.3f crossingsPerExpr old=%d new=1 (counted, host direct call)\n",
           calc_ms, acc, (int)strlen(expr) + 3);
    /* Hangul recomposition exactness */
    if (strcmp(laghu_builtin_recompose("\xe1\x84\x80\xe1\x85\xa1\xe1\x86\xa8"), "\xea\xb0\x81") != 0) { printf("FAIL hangul recompose\n"); fails++; }
    if (strcmp(laghu_builtin_foldCase("\xe1\x84\x80\xe1\x85\xa1\xe1\x86\xa8"), "\xea\xb0\x81") != 0) { printf("FAIL hangul fold recompose\n"); fails++; }
    printf("bench0303 %s\n", fails ? "FAIL" : "PASS");
    return fails ? 1 : 0;
}
'''
with tempfile.TemporaryDirectory() as td:
    td = pathlib.Path(td)
    (td / "bench.laghu").write_text(SRC)
    subprocess.run([LAGHU, "build", str(td / "bench.laghu"), "-o", str(td / "out")],
                   check=True, capture_output=True, text=True)
    (td / "harness.c").write_text(HARNESS)
    r = subprocess.run(["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Wno-unused-function",
                    "-I", "tests/jni_stub", f'-DLAGHU_NATIVE_C="{td}/out/native.c"',
                    "-o", str(td / "bench"), str(td / "harness.c"), "-ldl", "-pthread", "-lm"],
                   capture_output=True, text=True)
    if r.returncode != 0:
        print(r.stdout); print(r.stderr, file=sys.stderr); sys.exit(1)
    r = subprocess.run([str(td / "bench")], capture_output=True, text=True)
    print(r.stdout, end="")
    if r.returncode != 0:
        print(r.stderr, file=sys.stderr)
        sys.exit(1)
