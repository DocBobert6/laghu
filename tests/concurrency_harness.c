/* Concurrency harness (0.10.0): structured tasks on the native pool —
   parallel checksum/order, cooperative cancellation, timeout, bounded
   channel order + backpressure, screen-leave and death drops. Includes
   generated Lab native.c; run O2 + ASan/UBSan by tests/run_tests.sh.
   Task indices follow examples/lab.laghu declaration order:
   0 cpuChunkTask, 1 parallelDemo, 2 longDelayDemo, 3 producerTask,
   4 consumerTask. Field indices follow LabState declaration order. */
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
enum { F_PARALLEL = 31, F_CANCEL = 32, F_LIFECYCLE = 33, F_TIMEOUT = 34,
       F_CHANNEL = 35, F_TASKUI = 36, F_SCRATCH = 37 };
static void sleep_ms(int ms) {
    struct timespec ts; ts.tv_sec = ms / 1000; ts.tv_nsec = (ms % 1000) * 1000000L;
    nanosleep(&ts, NULL);
}
/* Poll UI delivery until the field holds PASS/FAIL or timeout. */
static int wait_field(char* field, int timeout_ms) {
    for (int waited = 0; waited < timeout_ms; waited += 5) {
        laghu_task_poll_ui();
        if (!strncmp(field, "PASS", 4) || !strncmp(field, "FAIL", 4)) return 1;
        sleep_ms(5);
    }
    laghu_task_poll_ui();
    return !strncmp(field, "PASS", 4) || !strncmp(field, "FAIL", 4);
}
static void spawn1(int task, const char* name, int field, long long arg, long long timeout) {
    long long args[4] = {arg, 0, 0, 0};
    char sargs[4][2048]; memset(sargs, 0, sizeof(sargs));
    LaghuTaskGroup* g = laghu_task_group_new(1, timeout, NULL);
    laghu_task_spawn(task, name, 0, field, args, sargs, g, 0);
}
int main(void) {
    laghu_defaults();
    laghu_navigate(5); /* ConcurrencySection scope */
    expect(g_nav[g_nav_depth - 1] == 5, "scope: on Concurrency screen");

    /* Parallel: 4 chunks sequential vs parallel, checksum exact. */
    spawn1(1, "parallelDemo", F_PARALLEL, 300000, 0);
    expect(wait_field(g_state.rParallel, 30000), "parallel: verdict delivered");
    printf("     %s\n", g_state.rParallel);
    expect(!strncmp(g_state.rParallel, "PASS", 4) &&
           strstr(g_state.rParallel, "checksumMatch=true"), "parallel: PASS checksum match");

    /* Cancellation: 10s task cancelled mid-flight. */
    snprintf(g_state.rCancel, sizeof(g_state.rCancel), "running");
    spawn1(2, "longDelayDemo", F_CANCEL, 10000, 0);
    sleep_ms(150);
    laghu_builtin_cancelTasks();
    expect(wait_field(g_state.rCancel, 5000), "cancel: notice delivered");
    printf("     %s\n", g_state.rCancel);
    expect(!strncmp(g_state.rCancel, "PASS", 4) &&
           strstr(g_state.rCancel, "cancelled=true") &&
           strstr(g_state.rCancel, "deliveredAfterCancel=false") &&
           !strstr(g_state.rCancel, "completed normally"),
           "cancel: PASS, result discarded, none delivered after");

    /* Timeout: 5s task, 200ms deadline. */
    snprintf(g_state.rTimeout, sizeof(g_state.rTimeout), "running");
    spawn1(2, "longDelayDemo", F_TIMEOUT, 5000, 200);
    expect(wait_field(g_state.rTimeout, 5000), "timeout: notice delivered");
    printf("     %s\n", g_state.rTimeout);
    expect(!strncmp(g_state.rTimeout, "PASS", 4) &&
           strstr(g_state.rTimeout, "timedOut=true"), "timeout: PASS labelled");
    for (int i = 0; i < 200 && atomic_load(&g_task_active) > 0; i++) sleep_ms(5);
    expect(atomic_load(&g_task_active) == 0, "timeout: worker exited after deadline");

    /* Channel parallel group: producer+consumer 1000, order+sum. */
    laghu_builtin_channelReset();
    snprintf(g_state.rChannel, sizeof(g_state.rChannel), "running");
    {
        long long args[4] = {1000, 0, 0, 0};
        char sargs[4][2048]; memset(sargs, 0, sizeof(sargs));
        LaghuTaskGroup* g = laghu_task_group_new(2, 0, NULL);
        laghu_task_spawn(3, "producerTask", 0, F_SCRATCH, args, sargs, g, 0);
        laghu_task_spawn(4, "consumerTask", 0, F_CHANNEL, args, sargs, g, 1);
    }
    expect(wait_field(g_state.rChannel, 30000), "channel: verdict delivered");
    printf("     %s\n", g_state.rChannel);
    expect(!strncmp(g_state.rChannel, "PASS", 4) &&
           strstr(g_state.rChannel, "messages=1000") &&
           strstr(g_state.rChannel, "ordered=true") &&
           strstr(g_state.rChannel, "sum=500500"), "channel: PASS order+count+sum");
    expect(g_state.taskScratch == 1000, "channel: producer result delivered in declaration order");

    /* Backpressure: producer alone fills capacity 16 and blocks. */
    laghu_builtin_channelReset();
    spawn1(3, "producerTask", F_SCRATCH, 100, 0);
    sleep_ms(300);
    long long bp = atomic_load(&g_chan_backpressure);
    printf("     backpressureEvents=%lld while consumer absent\n", bp);
    expect(bp >= 1, "channel: backpressure counted when full");
    spawn1(4, "consumerTask", F_CHANNEL, 100, 0);
    snprintf(g_state.rChannel, sizeof(g_state.rChannel), "running");
    expect(wait_field(g_state.rChannel, 10000), "channel: drains after consumer spawns");
    printf("     %s\n", g_state.rChannel);
    expect(!strncmp(g_state.rChannel, "PASS", 4), "channel: PASS after backpressure drain");

    /* Lifecycle: leave the screen mid-task; result dropped+counted. */
    snprintf(g_state.rTaskLifecycle, sizeof(g_state.rTaskLifecycle), "running");
    long long dropped0 = atomic_load(&g_task_dropped);
    spawn1(2, "longDelayDemo", F_LIFECYCLE, 10000, 0);
    sleep_ms(150);
    laghu_back();
    for (int i = 0; i < 200 && atomic_load(&g_task_active) > 0; i++) sleep_ms(5);
    laghu_task_poll_ui();
    printf("     lifecycle field=%s stats: %s\n", g_state.rTaskLifecycle, laghu_task_stats());
    expect(atomic_load(&g_task_dropped) > dropped0, "lifecycle: dropped counter rose");
    expect(strcmp(g_state.rTaskLifecycle, "running") == 0,
           "lifecycle: no result delivered after screen leave");
    expect(strstr(laghu_task_stats(), "lastDropReason=screenLeave") != NULL,
           "lifecycle: drop reason screenLeave");
    laghu_navigate(5);

    /* Simulated death: cancel-all with reason death + generation bump. */
    snprintf(g_state.rTaskLifecycle, sizeof(g_state.rTaskLifecycle), "running");
    dropped0 = atomic_load(&g_task_dropped);
    spawn1(2, "longDelayDemo", F_LIFECYCLE, 10000, 0);
    sleep_ms(150);
    laghu_task_cancel_all("death");
    for (int i = 0; i < 200 && atomic_load(&g_task_active) > 0; i++) sleep_ms(5);
    laghu_task_poll_ui();
    printf("     death field=%s stats: %s\n", g_state.rTaskLifecycle, laghu_task_stats());
    expect(atomic_load(&g_task_dropped) > dropped0, "death: dropped counter rose");
    expect(strcmp(g_state.rTaskLifecycle, "running") == 0,
           "death: no result delivered after death");
    expect(strstr(laghu_task_stats(), "lastDropReason=death") != NULL,
           "death: drop reason death");

    printf("     final stats: %s\n", laghu_task_stats());
    expect(atomic_load(&g_task_active) == 0, "pool idle at end");
    if (failures) { printf("concurrency harness: %d FAILURES\n", failures); return 1; }
    printf("concurrency harness: all ok\n");
    return 0;
}
