#include <jni.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "gryt.h"

/* Bytes, not jstring: JNI's string calls use modified UTF-8, which mangles emoji. */
static char *nul_terminated(JNIEnv *env, jbyteArray bytes) {
    jsize n = (*env)->GetArrayLength(env, bytes);
    char *s = malloc((size_t)n + 1);
    if (s == NULL) return NULL;
    (*env)->GetByteArrayRegion(env, bytes, 0, n, (jbyte *)s);
    s[n] = '\0';
    return s;
}

static JavaVM *vm;
static pthread_key_t attached;

static void detach(void *env) {
    (*vm)->DetachCurrentThread(vm);
}

JNIEXPORT jint JNI_OnLoad(JavaVM *loaded, void *reserved) {
    vm = loaded;
    if (pthread_key_create(&attached, detach) != 0) return JNI_ERR;
    return JNI_VERSION_1_6;
}

typedef struct {
    jobject receiver;
    jmethodID on_event;
} Receiver;

static void deliver(void *user_data, const char *event_json) {
    Receiver *r = user_data;
    JNIEnv *env;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) == JNI_EDETACHED) {
        if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) return;
        pthread_setspecific(attached, env);
    }
    jsize n = (jsize)strlen(event_json);
    jbyteArray bytes = (*env)->NewByteArray(env, n);
    if (bytes == NULL) return;
    (*env)->SetByteArrayRegion(env, bytes, 0, n, (const jbyte *)event_json);
    (*env)->CallVoidMethod(env, r->receiver, r->on_event, bytes);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, bytes);
}

JNIEXPORT jlong JNICALL Java_chat_gryt_core_GrytNative_sessionSetEventReceiver(JNIEnv *env, jobject self, jlong session, jobject receiver) {
    Receiver *r = malloc(sizeof *r);
    if (r == NULL) return 0;
    r->receiver = (*env)->NewGlobalRef(env, receiver);
    jclass cls = (*env)->GetObjectClass(env, receiver);
    r->on_event = (*env)->GetMethodID(env, cls, "onEvent", "([B)V");
    (*env)->DeleteLocalRef(env, cls);
    if (r->on_event == NULL) {
        (*env)->DeleteGlobalRef(env, r->receiver);
        free(r);
        return 0;
    }
    gryt_session_set_event_callback((GrytSession *)(intptr_t)session, deliver, r);
    return (jlong)(intptr_t)r;
}

JNIEXPORT void JNICALL Java_chat_gryt_core_GrytNative_receiverFree(JNIEnv *env, jobject self, jlong receiver) {
    Receiver *r = (Receiver *)(intptr_t)receiver;
    if (r == NULL) return;
    (*env)->DeleteGlobalRef(env, r->receiver);
    free(r);
}

JNIEXPORT jlong JNICALL Java_chat_gryt_core_GrytNative_sessionNew(JNIEnv *env, jobject self, jbyteArray config) {
    char *c = nul_terminated(env, config);
    GrytSession *s = gryt_session_new(c, NULL);
    free(c);
    return (jlong)(intptr_t)s;
}

JNIEXPORT jint JNICALL Java_chat_gryt_core_GrytNative_sessionSendJson(JNIEnv *env, jobject self, jlong session, jbyteArray command) {
    char *c = nul_terminated(env, command);
    int r = gryt_session_send_json((GrytSession *)(intptr_t)session, c);
    free(c);
    return r;
}

JNIEXPORT jbyteArray JNICALL Java_chat_gryt_core_GrytNative_sessionPollEventJson(JNIEnv *env, jobject self, jlong session) {
    char *e = gryt_session_poll_event_json((GrytSession *)(intptr_t)session);
    if (e == NULL) return NULL;
    jsize n = (jsize)strlen(e);
    jbyteArray out = (*env)->NewByteArray(env, n);
    if (out != NULL) (*env)->SetByteArrayRegion(env, out, 0, n, (const jbyte *)e);
    gryt_string_free(e);
    return out;
}

JNIEXPORT void JNICALL Java_chat_gryt_core_GrytNative_sessionFree(JNIEnv *env, jobject self, jlong session) {
    gryt_session_free((GrytSession *)(intptr_t)session);
}
