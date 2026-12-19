/* Memory/interop harness (0.11.0): frame arena peak/reset, generational
   handle stale detection, allocation leak baseline, SoA scan checksum,
   and FFI known vectors (C lab_native.c + Rust rust_ffi.rs via C ABI,
   linked by tests/run_tests.sh). Includes generated Lab native.c;
   run O2 + ASan/UBSan. */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "jni_stub/jni.h"
#include LAGHU_NATIVE_C

static int failures = 0;
static void expect(int cond, const char* what) {
    printf("%s %s\n", cond ? "ok  " : "FAIL", what);
    if (!cond) failures++;
}

int main(void) {
    laghu_defaults();

    /* Arena: bump temporaries, peak recorded, freed whole at end. */
    laghu_arena_begin();
    const char* t = laghu_builtin_arenaString("laghu arena temporary text");
    long long bytes = laghu_builtin_arenaBytes(4096);
    long long used = laghu_builtin_arenaUsed();
    expect(bytes == 4096 && used > 4096, "arena: used inside block > 4096");
    expect(strcmp(t, "laghu arena temporary text") == 0, "arena: string readable inside block");
    long long crc_inside = labCrc32(t);
    expect(crc_inside > 0, "arena+ffi: crc of arena string computed inside block");
    laghu_arena_end();
    expect(laghu_builtin_arenaUsed() == 0, "arena: used=0 after whole free");
    const char* stats = laghu_builtin_arenaStats();
    printf("     %s\n", stats);
    expect(strstr(stats, "arenaPeak=") && !strstr(stats, "arenaPeak=0 "),
           "arena: peak high-water recorded");
    expect(strstr(stats, "arenaResets=1") != NULL, "arena: reset counted");

    /* Handles: alloc/get/free, stale reads -1, recycle does not
       resurrect the stale handle (generation bump). */
    long long h = laghu_builtin_handleAlloc(4242);
    expect(h > 0 && laghu_builtin_handleGet(h) == 4242, "handle: alloc/get");
    expect(laghu_builtin_handleFree(h) == 1, "handle: free");
    expect(laghu_builtin_handleGet(h) == -1, "handle: stale reads -1");
    long long h2 = laghu_builtin_handleAlloc(777);
    expect(laghu_builtin_handleGet(h) == -1, "handle: stale after recycle still -1");
    expect(laghu_builtin_handleGet(h2) == 777, "handle: recycled slot holds new value");
    expect(laghu_builtin_handleFree(h2) == 1, "handle: recycled free");
    expect(laghu_builtin_handleFree(h2) == 0, "handle: double free labelled 0");
    printf("     %s\n", laghu_builtin_handleStats());

    /* Lab demo functions through the Laghu surface. */
    laghu_labArenaDemo(&g_state);
    printf("     %s\n", g_state.rArena);
    expect(!strncmp(g_state.rArena, "PASS", 4), "labArenaDemo PASS");
    laghu_labHandleDemo(&g_state);
    printf("     %s\n", g_state.rHandle);
    expect(!strncmp(g_state.rHandle, "PASS", 4), "labHandleDemo PASS");

    /* Allocation accounting + leak baseline. */
    const char* alloc = laghu_builtin_labAllocStats();
    printf("     %s\n", alloc);
    expect(strstr(alloc, "allocs strings=") && strstr(alloc, "liveBytesApprox="),
           "alloc stats: categories present");
    /* Run-all audit (0.12.1): retained state items are named in alloc
       stats so live counts are not misread as a leak. */
    laghu_builtin_labEnsureItems(100);
    alloc = laghu_builtin_labAllocStats();
    printf("     %s\n", alloc);
    expect(strstr(alloc, "stateItemsRetained=100") != NULL,
           "alloc stats: retained state items labelled");
    laghu_defaults();
    const char* leak = laghu_builtin_labAllocLeak();
    printf("     %s\n", leak);
    expect(!strncmp(leak, "PASS", 4), "leak check: live counters return to baseline");

    /* Layout + SoA scan. */
    const char* layout = laghu_builtin_labLayout();
    expect(strstr(layout, "record LabItem size=32 layout=soa pinned=no") != NULL,
           "layout: LabItem soa size 32");
    expect(strstr(layout, "pvNode size=272") != NULL, "layout: pv node size");
    const char* soa = laghu_builtin_labSoaScan();
    printf("     %s\n", soa);
    expect(!strncmp(soa, "PASS", 4) && strstr(soa, "checksumMatch=true"),
           "soa scan: checksum match");
    const char* soa_stored = laghu_builtin_labSoaStored();
    printf("     %s\n", soa_stored);
    expect(!strncmp(soa_stored, "PASS", 4) && strstr(soa_stored, "layout=soa-columns")
           && strstr(soa_stored, "checksumMatch=true"),
           "soa stored: column scan checksum + sharing");

    /* FFI known vectors: C CRC32 + reverse, Rust Adler via C ABI. */
    expect(labCrc32("123456789") == 3421780262LL, "ffi C: crc32 known vector");
    expect(strcmp(labReverse("Laghu"), "uhgaL") == 0, "ffi C: reverse");
    expect(laghuRustAdler("Wikipedia") == 300286872LL, "ffi Rust: adler known vector");
    laghu_labFfiDemo(&g_state);
    printf("     %s\n", g_state.rFfi);
    expect(!strncmp(g_state.rFfi, "PASS", 4), "labFfiDemo PASS");

    /* JNI work unit (0.11.1 regression): 1000 partitioned calls
       (start=k, count=1) must sum (mod 1000000007) to the one
       batched call (start=0, count=1000) — identical native work.
       The 0.11.0 form returned 0 for every n=1 call. */
    {
        long long per_call = 0;
        for (long long k = 0; k < 1000; k++)
            per_call += laghu_builtin_labJniWork(k, 1);
        long long batched = laghu_builtin_labJniWork(0, 1000);
        printf("     jniWork perCall=%lld batched=%lld\n",
               per_call % 1000000007LL, batched);
        expect(per_call % 1000000007LL == batched && batched != 0,
               "jni work: partitioned sum equals batched sum");
        expect(laghu_builtin_labJniWork(0, 1) != 0,
               "jni work: single unit nonzero");
    }

    printf(failures ? "MEMORY HARNESS FAILED (%d)\n" : "MEMORY HARNESS PASSED\n", failures);
    return failures ? 1 : 0;
}
