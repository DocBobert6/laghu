/* Memcheck guard (0.30.1): record locals cloned on binding must
   release at scope exit / return. Before the fix a comparator
   binding two records per comparison leaked ~4 records per
   comparison and grew a resident process to ~4.2GB on device
   (openLauncher find). This harness runs the Lab core demo (10k
   record-local iterations per run) 200 times and gates live
   record count + RSS growth, plus the F64 exposed-fun JNI symbol
   and string intrinsics directly. */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "jni_stub/jni.h"
#include LAGHU_NATIVE_C

static long long rss_kb(void) {
    FILE* f = fopen("/proc/self/statm", "r");
    if (!f) return -1;
    long long pages = 0, resident = 0;
    int ok = fscanf(f, "%lld %lld", &pages, &resident);
    fclose(f);
    return ok == 2 ? resident * 4 : -1;
}

int main(void) {
    int failures = 0;
    laghu_defaults();
    laghu_labCore0301Demo(&g_state);
    printf("     core0301 -> %s\n", g_state.rCore0301);
    if (strncmp(g_state.rCore0301, "PASS", 4) != 0) failures++;
    long long live0 = g_laghu_rec_labitem_live;
    long long rss0 = rss_kb();
    for (int i = 0; i < 200; i++) laghu_labCore0301Demo(&g_state);
    long long live1 = g_laghu_rec_labitem_live;
    long long rss1 = rss_kb();
    printf("     memcheck liveRecords %lld -> %lld rssKb %lld -> %lld\n",
           live0, live1, rss0, rss1);
    if (live1 > live0 + 8) { printf("FAIL live records grew\n"); failures++; }
#if defined(__SANITIZE_ADDRESS__)
    /* ASan quarantine inflates RSS by design; live-record count
       is the leak gate under ASan, RSS gates the O2 run. */
    (void)rss0; (void)rss1;
#else
    if (rss0 >= 0 && rss1 >= 0 && rss1 - rss0 > 128 * 1024) {
        printf("FAIL RSS grew over 128MB\n"); failures++;
    }
#endif
    double p = Java_app_laghu_proto_MainActivity_nativeLabPowCheck(NULL, NULL);
    if (p != 1024.0) { printf("FAIL F64 exposed JNI pow=%g\n", p); failures++; }
    if (laghu_builtin_codepointCount("a\xc3\xa9\xf0\x9f\x8e\xa9") != 3) failures++;
    if (strcmp(laghu_builtin_foldCase("AbC \xc3\x80\xc3\x89"), "abc \xc3\xa0\xc3\xa9") != 0) failures++;
    if (laghu_builtin_pow(2.0, 10.0) != 1024.0) failures++;
    printf("MEMCHECK HARNESS %s\n", failures ? "FAIL" : "PASS");
    return failures ? 1 : 0;
}
