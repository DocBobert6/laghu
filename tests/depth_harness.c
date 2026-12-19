/* Depth/win harness: specialize-first generic record payloads
   (clones + explicit @specialize + List<Record> clone), hashed
   Set<String>/Set<Int> at 5000 elements, and tuned hashed Map
   lookup at 10000 entries. Includes the
   generated Lab native.c directly; run O2 + ASan/UBSan by
   tests/run_tests.sh. Verdicts are computed from measured values
   inside the Lab demos themselves; this harness only gates PASS. */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "jni_stub/jni.h"
#include LAGHU_NATIVE_C

static int failures = 0;
static void expect_pass(const char* verdict, const char* what) {
    printf("     %s -> %s\n", what, verdict);
    if (strncmp(verdict, "PASS", 4) != 0) {
        printf("FAIL %s\n", what);
        failures++;
    } else {
        printf("ok   %s\n", what);
    }
}

int main(void) {
    laghu_defaults();
    laghu_labGenericRecordDemo(&g_state);
    expect_pass(g_state.rGenericRecord, "generic record payloads");
    laghu_labSetDemo(&g_state);
    expect_pass(g_state.rSet, "set surface + 5000 sharing/round-trip");
    laghu_labMapDemo(&g_state);
    expect_pass(g_state.rMap, "map surface + hashed 10000 lookup");
    /* Set state survived the verdict round-trips as values. */
    if (!laghu_set_contains_str(&g_state.tags, "alpha")
        || g_state.tags.len != 1 || g_state.numbers.len != 2) {
        printf("FAIL set fields restored after verdicts\n");
        failures++;
    }
    printf("DEPTH HARNESS %s\n", failures ? "FAIL" : "PASS");
    return failures ? 1 : 0;
}
