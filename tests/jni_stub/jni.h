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
#define JNI_OK 0
#define JNI_EDETACHED (-2)
#define JNI_VERSION_1_6 0x00010006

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
typedef void* jmethodID;
struct JNIInvokeInterface_;
typedef const struct JNIInvokeInterface_* JavaVM;
struct JNIInvokeInterface_ {
    jint (*GetEnv)(JavaVM*, void**, jint);
    jint (*AttachCurrentThread)(JavaVM*, void**, void*);
    jint (*DetachCurrentThread)(JavaVM*);
};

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
    jint (*GetJavaVM)(JNIEnv*, JavaVM**);
    jobject (*NewGlobalRef)(JNIEnv*, jobject);
    jmethodID (*GetStaticMethodID)(JNIEnv*, jclass, const char*, const char*);
    jlong (*CallStaticLongMethod)(JNIEnv*, jclass, jmethodID, ...);
    jboolean (*ExceptionCheck)(JNIEnv*);
    void (*ExceptionClear)(JNIEnv*);
};

#endif
