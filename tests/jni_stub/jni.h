/* Minimal host JNI stub: just enough to compile laghu-generated native.c
   on the host for state serialize/restore regression tests. Not Android. */
#ifndef LAGHU_TEST_JNI_H
#define LAGHU_TEST_JNI_H
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#define JNIEXPORT
#define JNICALL
#define JNI_TRUE 1
#define JNI_FALSE 0

typedef const char* jstring;
typedef void* jobject;
typedef void* jclass;
typedef void** jobjectArray;
typedef long long* jlongArray;
typedef long long jlong;
typedef unsigned char jboolean;
typedef double jdouble;
typedef int jint;
typedef jint jsize;

struct JNINativeInterface_;
typedef const struct JNINativeInterface_* JNIEnv;

struct JNINativeInterface_ {
    jstring (*NewStringUTF)(JNIEnv*, const char*);
    const char* (*GetStringUTFChars)(JNIEnv*, jstring, jboolean*);
    void (*ReleaseStringUTFChars)(JNIEnv*, jstring, const char*);
    jclass (*FindClass)(JNIEnv*, const char*);
    jobjectArray (*NewObjectArray)(JNIEnv*, jsize, jclass, jobject);
    void (*SetObjectArrayElement)(JNIEnv*, jobjectArray, jsize, jobject);
    jlongArray (*NewLongArray)(JNIEnv*, jsize);
    void (*SetLongArrayRegion)(JNIEnv*, jlongArray, jsize, jsize, const jlong*);
};

#endif
