/* Regression harness for pillar-3 state-migration discipline.
   Device-found 2026-12-17: hello.apk installed over weather.apk (same
   package) restored weather's persisted state positionally into hello's
   schema, greeting "Hello, 72". Phase 1.1: persisted state carries a
   schema fingerprint + descriptor line (field name:type + screens);
   restore migrates only on exact name+type match (added default,
   removed dropped, type-changed reset alone, nav by screen name).
   Weather's descriptor has no count:Int/name:String, so weather ->
   hello still yields defaults — never "Hello, 72". Legacy saves
   without a descriptor restore positionally only on exact
   fingerprint match (weather carry), else defaults.
   Linked against laghu-generated hello native.c (host JNI stub).
   argv[1] = weather schema fingerprint header (e.g. laghustate1:0123...). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "jni_stub/jni.h"

/* Copy: nativeSerialize frees its buffer after NewStringUTF, so
   returning the pointer would dangle (ASan heap-use-after-free). */
static jstring stub_new_string(JNIEnv* env, const char* s) {
    static char buf[65536];
    (void)env;
    snprintf(buf, sizeof(buf), "%s", s ? s : "");
    return buf;
}
static const char* stub_get_chars(JNIEnv* env, jstring s, jboolean* copy) {
    (void)env; if (copy) *copy = JNI_FALSE; return s;
}
static void stub_release(JNIEnv* env, jstring s, const char* c) { (void)env; (void)s; (void)c; }
static jclass stub_find_class(JNIEnv* env, const char* n) { (void)env; (void)n; return NULL; }
static jobjectArray stub_new_obj_array(JNIEnv* env, jsize n, jclass c, jobject i) {
    (void)env; (void)c; (void)i; return calloc((size_t)(n > 0 ? n : 1), sizeof(void*));
}
static void stub_set_obj(JNIEnv* env, jobjectArray a, jsize i, jobject v) { (void)env; a[i] = v; }
static jlongArray stub_new_long_array(JNIEnv* env, jsize n) {
    (void)env; return calloc((size_t)(n > 0 ? n : 1), sizeof(jlong));
}
static void stub_set_long_region(JNIEnv* env, jlongArray a, jsize s, jsize n, const jlong* v) {
    (void)env; memcpy(a + s, v, (size_t)n * sizeof(jlong));
}
static const struct JNINativeInterface_ kTable = {
    stub_new_string, stub_get_chars, stub_release, stub_find_class,
    stub_new_obj_array, stub_set_obj, stub_new_long_array, stub_set_long_region
};
static JNIEnv kEnv = &kTable;

/* Generated hello surface */
extern jstring Java_app_laghu_proto_MainActivity_nativeSerialize(JNIEnv*, jobject);
extern void Java_app_laghu_proto_MainActivity_nativeRestore(JNIEnv*, jobject, jstring);
extern jlong Java_app_laghu_proto_MainActivity_nativeGetCount(JNIEnv*, jobject);
extern void Java_app_laghu_proto_MainActivity_nativeSetCount(JNIEnv*, jobject, jlong);
extern jstring Java_app_laghu_proto_MainActivity_nativeGetName(JNIEnv*, jobject);
extern void Java_app_laghu_proto_MainActivity_nativeSetName(JNIEnv*, jobject, jstring);

static int failures = 0;
static void expect_defaults(const char* what) {
    const char* name = Java_app_laghu_proto_MainActivity_nativeGetName(&kEnv, NULL);
    long long count = Java_app_laghu_proto_MainActivity_nativeGetCount(&kEnv, NULL);
    if (strcmp(name, "the maintainer") == 0 && count == 0) {
        printf("ok   %s -> defaults (the maintainer, 0)\n", what);
    } else {
        printf("FAIL %s -> name=%s count=%lld, want the maintainer/0\n", what, name, count);
        failures++;
    }
}

static void expect_values(const char* what, const char* want_name, long long want_count) {
    const char* name = Java_app_laghu_proto_MainActivity_nativeGetName(&kEnv, NULL);
    long long count = Java_app_laghu_proto_MainActivity_nativeGetCount(&kEnv, NULL);
    if (strcmp(name, want_name) == 0 && count == want_count) {
        printf("ok   %s -> (%s, %lld)\n", what, name, count);
    } else {
        printf("FAIL %s -> name=%s count=%lld, want %s/%lld\n",
               what, name, count, want_name, want_count);
        failures++;
    }
}
static void dirty(void) {
    Java_app_laghu_proto_MainActivity_nativeSetCount(&kEnv, NULL, 9);
    Java_app_laghu_proto_MainActivity_nativeSetName(&kEnv, NULL, "Changed");
}

int main(int argc, char** argv) {
    if (argc < 2) { printf("FAIL usage: state_harness <weather-schema-header>\n"); return 1; }

    /* 1. Legacy weather bytes (fingerprint, no descriptor) into hello:
       foreign legacy save defaults, never positional. */
    char weather_bytes[1024];
    snprintf(weather_bytes, sizeof(weather_bytes),
             "%s\nDry Ridge, KY\n72\nClear\n1\n\nNow 72\n", argv[1]);
    Java_app_laghu_proto_MainActivity_nativeSetCount(&kEnv, NULL, 9);
    Java_app_laghu_proto_MainActivity_nativeSetName(&kEnv, NULL, "Changed");
    Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL, weather_bytes);
    expect_defaults("weather-schema state into hello");

    /* 2. Pre-fingerprint weather bytes (the exact 0.1.0 device case). */
    Java_app_laghu_proto_MainActivity_nativeSetCount(&kEnv, NULL, 9);
    Java_app_laghu_proto_MainActivity_nativeSetName(&kEnv, NULL, "Changed");
    Java_app_laghu_proto_MainActivity_nativeRestore(
        &kEnv, NULL, "Dry Ridge, KY\n72\nClear\n1\n\nNow 72\n");
    expect_defaults("pre-fingerprint weather state into hello");

    /* 3. Matching schema round-trips. */
    Java_app_laghu_proto_MainActivity_nativeSetCount(&kEnv, NULL, 7);
    Java_app_laghu_proto_MainActivity_nativeSetName(&kEnv, NULL, "Ada");
    const char* ser = Java_app_laghu_proto_MainActivity_nativeSerialize(&kEnv, NULL);
    char saved[1024];
    snprintf(saved, sizeof(saved), "%s", ser);
    if (strncmp(saved, "laghustate1:", 10) != 0) {
        printf("FAIL serialize missing schema header: %.40s\n", saved);
        failures++;
    } else {
        printf("ok   serialize carries schema header\n");
    }
    Java_app_laghu_proto_MainActivity_nativeSetCount(&kEnv, NULL, 0);
    Java_app_laghu_proto_MainActivity_nativeSetName(&kEnv, NULL, "X");
    Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL, saved);
    const char* name = Java_app_laghu_proto_MainActivity_nativeGetName(&kEnv, NULL);
    long long count = Java_app_laghu_proto_MainActivity_nativeGetCount(&kEnv, NULL);
    if (strcmp(name, "Ada") == 0 && count == 7) {
        printf("ok   matching-schema restore round-trips (Ada, 7)\n");
    } else {
        printf("FAIL round-trip -> name=%s count=%lld, want Ada/7\n", name, count);
        failures++;
    }

    /* 4. Serialize carries the descriptor line after the header. */
    if (strstr(saved, "\nschema2\tf:count:Int\tf:name:String\ts:Hello\n") != NULL) {
        printf("ok   serialize carries schema descriptor line\n");
    } else {
        printf("FAIL serialize missing descriptor line: %.120s\n", saved);
        failures++;
    }

    /* 5. Legacy exact-fingerprint save (descriptor stripped) still
       restores positionally — the weather-carry path. */
    {
        char legacy[1024];
        const char* nl1 = strchr(saved, '\n');
        const char* nl2 = nl1 ? strchr(nl1 + 1, '\n') : NULL;
        if (!nl1 || !nl2) { printf("FAIL legacy strip setup\n"); failures++; }
        else {
            size_t head = (size_t)(nl1 - saved) + 1;
            memcpy(legacy, saved, head);
            strcpy(legacy + head, nl2 + 1);
            dirty();
            Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL, legacy);
            expect_values("legacy exact-fingerprint positional restore", "Ada", 7);
        }
    }

    /* 6. Weather descriptor save into hello: no exact name+type match
       (weather has no count/name), so defaults — greeting is never
       populated from weather tempF/location. */
    {
        char weather_desc[2048];
        snprintf(weather_desc, sizeof(weather_desc),
            "%s\n"
            "schema2\tf:location:String\tf:latMicro:Int\tf:lonMicro:Int"
            "\tf:tempF:Int\tf:condition:String\tf:useFahrenheit:Bool"
            "\tf:query:String\tf:loading:Bool\tf:error:String"
            "\tf:status:String\tf:hourly:List<String>\ts:Weather\n"
            "Dry Ridge, KY\n38682010\n-84589940\n72\nClear\n1\n\n0\n\n"
            "Not fetched yet\nNow 72\nnav:0\n", argv[1]);
        dirty();
        Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL, weather_desc);
        expect_defaults("weather descriptor state into hello (no name+type match)");
    }

    /* 7. Migration added/removed: old schema had count+oldField, new
       name field is added (defaults), oldField drops. */
    dirty();
    Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL,
        "laghustate1:0000000000000000\n"
        "schema2\tf:count:Int\tf:oldField:String\ts:Hello\n"
        "42\ngone\nnav:0\n");
    expect_values("migration added-default + removed-dropped", "the maintainer", 42);

    /* 8. Migration preserved + removed between preserved fields. */
    dirty();
    Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL,
        "laghustate1:0000000000000000\n"
        "schema2\tf:count:Int\tf:oldField:String\tf:name:String\ts:Hello\n"
        "7\ngone\nAda\nnav:0\n");
    expect_values("migration preserved around removed field", "Ada", 7);

    /* 9. Type-changed field resets alone; preserved field survives. */
    dirty();
    Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL,
        "laghustate1:0000000000000000\n"
        "schema2\tf:name:String\tf:count:String\ts:Hello\n"
        "Ada\n999\nnav:0\n");
    expect_values("migration type-changed count resets only", "Ada", 0);

    /* 10. Reordered fields migrate by name, not position. */
    dirty();
    Java_app_laghu_proto_MainActivity_nativeRestore(&kEnv, NULL,
        "laghustate1:0000000000000000\n"
        "schema2\tf:name:String\tf:count:Int\ts:Hello\n"
        "Grace\n3\nnav:0\n");
    expect_values("migration reordered fields by name", "Grace", 3);

    printf(failures ? "STATE SCHEMA TESTS FAILED\n" : "STATE SCHEMA TESTS PASSED\n");
    return failures ? 1 : 0;
}
