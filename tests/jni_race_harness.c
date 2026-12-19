/* 0.17.2 regression harness (the maintainer device SIGSEGV, bug report
   2026-12-18 13:34): Matched installed over Lab, memory scenario end.
   Root cause: generated host calls JNI from UI thread
   (refresh/persist/deliverLabResult) and executor thread (scenario
   clear/ensure/serialize/allocStats) concurrently; g_state,
   persistent-vector refcounts and static verdict buffers were
   unguarded, so clear freed item title strings while serialize/row
   reads dereferenced them (fault addr was ASCII string bytes).
   Fix: every JNI entry point holds a recursive native mutex.
   This harness includes generated Matched native.c, restores a
   Lab-shaped descriptor save (overlapping verdict fields, LabItem
   items type mismatch dropped, long verdicts), then hammers the
   real JNI surface from four threads. Run O2 + ASan/UBSan. */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <pthread.h>
#include "jni_stub/jni.h"
#include LAGHU_NATIVE_C

static jstring stub_new_string(JNIEnv* env, const char* s) {
    (void)env;
    if (!s) s = "";
    char* copy = (char*)malloc(strlen(s) + 1);
    strcpy(copy, s);
    return copy;
}
static const char* stub_get_chars(JNIEnv* env, jstring s, jboolean* copy) {
    (void)env; if (copy) *copy = JNI_FALSE; return s;
}
static void stub_release(JNIEnv* env, jstring s, const char* c) {
    (void)env; (void)s; (void)c;
}
static jclass stub_find_class(JNIEnv* env, const char* n) {
    (void)env; (void)n; return NULL;
}
static jobjectArray stub_new_obj_array(JNIEnv* env, jsize n, jclass c, jobject i) {
    (void)env; (void)c; (void)i;
    return calloc((size_t)(n > 0 ? n : 1), sizeof(void*));
}
static void stub_set_obj(JNIEnv* env, jobjectArray a, jsize i, jobject v) {
    (void)env; a[i] = v;
}
static jlongArray stub_new_long_array(JNIEnv* env, jsize n) {
    (void)env; return calloc((size_t)(n > 0 ? n : 1), sizeof(jlong));
}
static void stub_set_long_region(JNIEnv* env, jlongArray a, jsize s,
                                 jsize n, const jlong* v) {
    (void)env; memcpy(a + s, v, (size_t)n * sizeof(jlong));
}
static const struct JNINativeInterface_ kTable = {
    stub_new_string, stub_get_chars, stub_release, stub_find_class,
    stub_new_obj_array, stub_set_obj, stub_new_long_array,
    stub_set_long_region
};
static JNIEnv kEnv = &kTable;
static volatile int g_stop = 0;
static int failures = 0;
static void expect(int cond, const char* what) {
    printf("%s %s\n", cond ? "ok  " : "FAIL", what);
    if (!cond) failures++;
}
#define JNI(name) Java_app_laghu_proto_MainActivity_##name

static void* serialize_thread(void* arg) {
    (void)arg;
    while (!g_stop) {
        char* s = (char*)JNI(nativeSerialize)(&kEnv, NULL);
        if (!s || strncmp(s, "laghustate1:", 12) != 0) abort();
        free(s);
    }
    return NULL;
}
static void* scenario_thread(void* arg) {
    (void)arg;
    for (int i = 0; i < 40; i++) {
        free((void*)JNI(nativeLabEnsureItems)(&kEnv, NULL));
        char* alloc = (char*)JNI(nativeLabAllocStats)(&kEnv, NULL);
        if (!alloc || !strstr(alloc, "tasksSpawned=0")) abort();
        free(alloc);
        JNI(nativeSetRMemAfterGc)(&kEnv, NULL,
            "PASS memoryScenario stage=afterGc optional=true "
            "leakAccounting=allocs_strings=10001_storage=initial|age=ini");
        free((void*)JNI(nativeLabClearItems)(&kEnv, NULL));
    }
    g_stop = 1;
    return NULL;
}
static void* ui_thread(void* arg) {
    (void)arg;
    while (!g_stop) {
        int n = JNI(nativeGetItemsCount)(&kEnv, NULL);
        for (int i = 0; i < n; i += 499) {
            free((void*)JNI(nativeGetItemsRow)(&kEnv, NULL, i));
        }
        free((void*)JNI(nativeCanvasCommands)(&kEnv, NULL, 0));
        free((void*)JNI(nativeGetRMemAfterGc)(&kEnv, NULL));
        JNI(nativeSetAnimTick)(&kEnv, NULL,
            JNI(nativeGetAnimTick)(&kEnv, NULL) + 1);
    }
    return NULL;
}

int main(void) {
    /* Lab-shaped save into Matched: labResult/animTick/verdict fields
       migrate by name+type, items:List<LabItem> type-mismatches
       List<MatchedItem> and drops to default, long verdicts truncate
       safely in char[1024] state buffers. */
    size_t cap = 2000000;
    char* s = (char*)malloc(cap);
    size_t o = 0;
    o += (size_t)snprintf(s + o, cap - o,
        "laghustate1:0000000000000000\n"
        "schema2\tf:labResult:String\tf:animTick:Int"
        "\tf:items:List<LabItem(id:Int;title:String;value:Int)>"
        "\tf:rMemoryScenario:String\tf:rMemAfterGc:String"
        "\ts:LabHome\ts:MemorySection\n");
    o += (size_t)snprintf(s + o, cap - o,
        "PASS old labResult storage=initial|age=ini");
    for (int i = 0; i < 2000; i++) s[o++] = 'x';
    o += (size_t)snprintf(s + o, cap - o, "\n951\n");
    for (int i = 0; i < 10000; i++) {
        if (i) s[o++] = '\t';
        o += (size_t)snprintf(s + o, cap - o,
            "%d\x1fItem %d weather station alpha\x1f%d",
            i, i, (i * 37) % 10000);
    }
    o += (size_t)snprintf(s + o, cap - o,
        "\nPASS memoryScenario old\n"
        "PASS afterGc old storage=initial|age=ini");
    for (int i = 0; i < 2000; i++) s[o++] = 'y';
    o += (size_t)snprintf(s + o, cap - o, "\nnav:0,6\n");
    JNI(nativeRestore)(&kEnv, NULL, s);
    free(s);
    expect(JNI(nativeGetItemsCount)(&kEnv, NULL) == 0,
           "migration: LabItem items type-mismatch dropped to default");
    expect(JNI(nativeGetAnimTick)(&kEnv, NULL) == 951,
           "migration: animTick preserved by name+type");
    char* lab = (char*)JNI(nativeGetLabResult)(&kEnv, NULL);
    expect(lab && strlen(lab) == 1023,
           "migration: long verdict truncated to char[1024] buffer");
    free(lab);

    free((void*)JNI(nativeLabEnsureItems)(&kEnv, NULL));
    expect(JNI(nativeGetItemsCount)(&kEnv, NULL) == 10000,
           "ensure: 10k items retained");
    char* ser = (char*)JNI(nativeSerialize)(&kEnv, NULL);
    expect(ser && strlen(ser) > 400000, "serialize: 10k state bytes");
    free(ser);

    pthread_t a, b, c;
    pthread_create(&a, NULL, serialize_thread, NULL);
    pthread_create(&c, NULL, ui_thread, NULL);
    pthread_create(&b, NULL, scenario_thread, NULL);
    pthread_join(b, NULL);
    pthread_join(a, NULL);
    pthread_join(c, NULL);
    expect(1, "race: concurrent serialize/clear/ensure/alloc/rows survived");

    free((void*)JNI(nativeLabEnsureItems)(&kEnv, NULL));
    free((void*)JNI(nativeLabClearItems)(&kEnv, NULL));
    char* alloc = (char*)JNI(nativeLabAllocStats)(&kEnv, NULL);
    printf("     %s\n", alloc);
    expect(alloc && strstr(alloc, "stateItemsRetained=0") != NULL,
           "afterGc: clear + allocStats labelled retained=0");
    free(alloc);
    ser = (char*)JNI(nativeSerialize)(&kEnv, NULL);
    expect(ser && strstr(ser, "storage=initial|age=ini") != NULL,
           "serialize after clear: verdict bytes intact");
    free(ser);
    printf(failures ? "JNI RACE HARNESS FAILED (%d)\n"
                    : "JNI RACE HARNESS PASSED\n", failures);
    return failures ? 1 : 0;
}
