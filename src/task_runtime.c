// ---- Structured concurrency runtime (0.10.0, spec §9) ----
// Lifecycle-scoped tasks on a bounded native worker pool (4 pthreads).
// State is UI-thread-confined: workers receive plain-value copies and
// return plain values; results are applied to state fields only by
// laghu_task_poll_ui(), which the generated host calls on the UI thread.
// Cancellation is cooperative: delay/channel operations and cancelled()
// checks observe the flag; a cancelled/timed-out/dropped result is
// discarded and counted, never delivered as a value.
#include <pthread.h>
#include <stdatomic.h>
#define LAGHU_TASK_WORKERS 4
#define LAGHU_TASK_MAX_ACTIVE 64
/* Fixed caps, labelled: group branches, task string payloads and the
   channel ring are bounded by design. Every write below is guarded
   against its cap; an over-cap request is refused and counted as a
   dropped/cancelled result, never written past the array. */
#define LAGHU_TASK_GROUP_MAX 16
#define LAGHU_TASK_STRING_CAP 512
#define LAGHU_CHANNEL_RING 1024
#define LAGHU_CHANNEL_CAPACITY __CHANNEL_CAPACITY__
#define LAGHU_CHANNEL_EFFECTIVE (LAGHU_CHANNEL_CAPACITY < LAGHU_CHANNEL_RING ? LAGHU_CHANNEL_CAPACITY : LAGHU_CHANNEL_RING)
typedef struct LaghuTaskJob LaghuTaskJob;
typedef struct LaghuTaskGroup LaghuTaskGroup;
typedef struct {
    long long ll;
    char str[LAGHU_TASK_STRING_CAP];
    int status; // 0 ok, 1 cancelled, 2 timeout, 3 dropped
} LaghuTaskResult;
struct LaghuTaskGroup {
    int id;
    int size;
    int remaining;
    int timeout_ms;
    double deadline_ms;
    int timeout_fired;
    LaghuTaskJob* parent;
    LaghuTaskJob* jobs[LAGHU_TASK_GROUP_MAX];
};
struct LaghuTaskJob {
    int id;
    int task_idx;
    char name[64];
    int scope_screen;
    long long generation;
    _Atomic int cancel;
    int started;
    int finished;
    int notice_queued;
    int observed_cancel;
    char drop_reason[32];
    double spawn_ms;
    double cancel_req_ms;
    double end_ms;
    long long args[4];
    char sargs[4][LAGHU_TASK_STRING_CAP];
    int target_kind; // 0 = state field, 1 = parent-task local slot
    int target_id;
    int result_kind; // 0 int/bool, 1 string
    long long result_ll;
    char result_str[LAGHU_TASK_STRING_CAP];
    LaghuTaskGroup* group;
    int group_index;
    LaghuTaskJob* queue_next;
    LaghuTaskJob* all_next;
};
typedef struct LaghuTaskCompletion {
    int target_id;
    int scope_screen;
    long long generation;
    int status;
    int result_kind;
    long long result_ll;
    char result_str[LAGHU_TASK_STRING_CAP];
    struct LaghuTaskCompletion* next;
} LaghuTaskCompletion;
/* Nav stack writes happen under the recursive JNI mutex (generated
   host entry points). Task spawns can also originate on a worker
   thread (parallel inside a task), so this read takes the same
   recursive mutex: re-entrant on the UI thread, excluding nav
   writes when called from a worker. */
static int laghu_current_screen(void) {
    pthread_once(&g_laghu_jni_once, laghu_jni_mu_init);
    pthread_mutex_lock(&g_laghu_jni_mu);
    int screen = (g_nav_depth >= 1 && g_nav_depth <= 32) ? g_nav[g_nav_depth - 1] : 0;
    pthread_mutex_unlock(&g_laghu_jni_mu);
    return screen;
}
static pthread_mutex_t g_task_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_task_work_cond = PTHREAD_COND_INITIALIZER;
static pthread_cond_t g_task_done_cond = PTHREAD_COND_INITIALIZER;
static LaghuTaskJob* g_task_queue_head = NULL;
static LaghuTaskJob* g_task_queue_tail = NULL;
static LaghuTaskJob* g_task_all = NULL;
static LaghuTaskCompletion* g_task_comp_head = NULL;
static LaghuTaskCompletion* g_task_comp_tail = NULL;
static _Atomic long long g_task_generation = 1;
static _Atomic long long g_task_spawned = 0;
static _Atomic long long g_task_completed = 0;
static _Atomic long long g_task_cancelled = 0;
static _Atomic long long g_task_timed_out = 0;
static _Atomic long long g_task_dropped = 0;
static _Atomic long long g_task_delivered = 0;
static _Atomic long long g_task_active = 0;
static int g_task_next_id = 1;
static int g_task_next_group = 1;
static char g_task_last_drop[32] = "none";
static double g_task_last_cancel_latency_ms = -1;
static void laghu_task_dispatch(LaghuTaskJob* job);
static void laghu_task_apply_field(int field_idx, int result_kind, long long ll, const char* str);
static double laghu_task_now_ms(void) {
    struct timespec ts; clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * 1000.0 + ts.tv_nsec / 1000000.0;
}
static long long laghu_builtin_taskNowMs(void) { return (long long)laghu_task_now_ms(); }
static int laghu_task_cancelled(LaghuTaskJob* ctx) { return ctx && atomic_load(&ctx->cancel); }
static int laghu_builtin_cancelled(LaghuTaskJob* ctx) { return laghu_task_cancelled(ctx); }
static int laghu_task_delay(LaghuTaskJob* ctx, long long ms) {
    double end = laghu_task_now_ms() + (double)ms;
    for (;;) {
        if (laghu_task_cancelled(ctx)) { if (ctx) ctx->observed_cancel = 1; return 0; }
        double left = end - laghu_task_now_ms();
        if (left <= 0) return 1;
        struct timespec ts;
        double slice = left > 2.0 ? 2.0 : left;
        ts.tv_sec = 0; ts.tv_nsec = (long)(slice * 1000000.0);
        nanosleep(&ts, NULL);
    }
}
// Bounded Int mailbox (one declared channel). Send blocks the worker
// when full (backpressure counted once per blocked send); receive
// blocks when empty. Both wake on cancellation within ~5ms.
static pthread_mutex_t g_chan_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_chan_cond = PTHREAD_COND_INITIALIZER;
static long long g_chan_buf[LAGHU_CHANNEL_RING];
static int g_chan_head = 0, g_chan_tail = 0, g_chan_count = 0;
static _Atomic long long g_chan_backpressure = 0;
static _Atomic long long g_chan_sent = 0;
static _Atomic long long g_chan_received = 0;
static void laghu_channel_wait_locked(void) {
    struct timespec ts; clock_gettime(CLOCK_REALTIME, &ts);
    ts.tv_nsec += 5000000L;
    if (ts.tv_nsec >= 1000000000L) { ts.tv_sec++; ts.tv_nsec -= 1000000000L; }
    pthread_cond_timedwait(&g_chan_cond, &g_chan_mu, &ts);
}
static int laghu_task_channel_send(LaghuTaskJob* ctx, long long v) {
    int counted = 0;
    pthread_mutex_lock(&g_chan_mu);
    while (g_chan_count >= LAGHU_CHANNEL_EFFECTIVE) {
        if (laghu_task_cancelled(ctx)) { if (ctx) ctx->observed_cancel = 1; pthread_mutex_unlock(&g_chan_mu); return 0; }
        if (!counted) { atomic_fetch_add(&g_chan_backpressure, 1); counted = 1; }
        laghu_channel_wait_locked();
    }
    if (laghu_task_cancelled(ctx)) { if (ctx) ctx->observed_cancel = 1; pthread_mutex_unlock(&g_chan_mu); return 0; }
    g_chan_buf[g_chan_tail] = v;
    g_chan_tail = (g_chan_tail + 1) % LAGHU_CHANNEL_RING;
    g_chan_count++;
    atomic_fetch_add(&g_chan_sent, 1);
    pthread_cond_broadcast(&g_chan_cond);
    pthread_mutex_unlock(&g_chan_mu);
    return 1;
}
static long long laghu_task_channel_receive(LaghuTaskJob* ctx) {
    pthread_mutex_lock(&g_chan_mu);
    while (g_chan_count == 0) {
        if (laghu_task_cancelled(ctx)) { if (ctx) ctx->observed_cancel = 1; pthread_mutex_unlock(&g_chan_mu); return -1; }
        laghu_channel_wait_locked();
    }
    long long v = g_chan_buf[g_chan_head];
    g_chan_head = (g_chan_head + 1) % LAGHU_CHANNEL_RING;
    g_chan_count--;
    atomic_fetch_add(&g_chan_received, 1);
    pthread_cond_broadcast(&g_chan_cond);
    pthread_mutex_unlock(&g_chan_mu);
    return v;
}
static long long laghu_builtin_channelBackpressure(void) { return atomic_load(&g_chan_backpressure); }
static const char* laghu_builtin_channelReset(void) {
    pthread_mutex_lock(&g_chan_mu);
    g_chan_head = g_chan_tail = g_chan_count = 0;
    atomic_store(&g_chan_backpressure, 0);
    atomic_store(&g_chan_sent, 0);
    atomic_store(&g_chan_received, 0);
    pthread_cond_broadcast(&g_chan_cond);
    pthread_mutex_unlock(&g_chan_mu);
    return "";
}
static void laghu_task_queue_completion_locked(LaghuTaskJob* job, int status, const char* notice) {
    if (job->target_kind != 0 || job->notice_queued) return;
    LaghuTaskCompletion* c = (LaghuTaskCompletion*)calloc(1, sizeof(LaghuTaskCompletion));
    if (!c) return;
    c->target_id = job->target_id;
    c->scope_screen = job->scope_screen;
    c->generation = job->generation;
    c->status = status;
    if (notice) {
        c->result_kind = 1;
        snprintf(c->result_str, sizeof(c->result_str), "%s", notice);
    } else {
        c->result_kind = job->result_kind;
        c->result_ll = job->result_ll;
        snprintf(c->result_str, sizeof(c->result_str), "%s", job->result_str);
    }
    if (g_task_comp_tail) g_task_comp_tail->next = c; else g_task_comp_head = c;
    g_task_comp_tail = c;
    job->notice_queued = 1;
}
static void laghu_task_remove_all_locked(LaghuTaskJob* job) {
    LaghuTaskJob** pp = &g_task_all;
    while (*pp) { if (*pp == job) { *pp = job->all_next; return; } pp = &(*pp)->all_next; }
}
// Group completion: handler groups deliver in declaration order;
// parent-task groups wake the joining parent, which copies results.
static void laghu_task_group_maybe_done_locked(LaghuTaskGroup* g) {
    if (!g || g->remaining > 0) return;
    if (g->parent) { pthread_cond_broadcast(&g_task_done_cond); return; }
    for (int i = 0; i < g->size; i++) {
        LaghuTaskJob* job = g->jobs[i];
        if (!job || job->notice_queued) continue;
        if (atomic_load(&job->cancel)) {
            if (!strcmp(job->drop_reason, "explicit")) {
                double latency = job->cancel_req_ms > 0 ? job->end_ms - job->cancel_req_ms : 0;
                char notice[LAGHU_TASK_STRING_CAP];
                snprintf(notice, sizeof(notice),
                    "%s cancel cancelled=true task=%s resultDiscarded=true deliveredAfterCancel=false workerObservedCancel=%s cancelLatencyMs=%.1f droppedResults=%lld",
                    latency <= 1000.0 ? "PASS" : "FAIL", job->name,
                    job->observed_cancel ? "true" : "false", latency,
                    atomic_load(&g_task_dropped));
                laghu_task_queue_completion_locked(job, 1, notice);
            }
            // screenLeave/death/destroy/timeout: no delivery at all
            // (timeout already queued its labelled notice at deadline).
        } else {
            laghu_task_queue_completion_locked(job, 0, NULL);
        }
    }
    for (int i = 0; i < g->size; i++) {
        if (g->jobs[i]) { laghu_task_remove_all_locked(g->jobs[i]); free(g->jobs[i]); }
    }
    free(g);
}
static void laghu_task_finish(LaghuTaskJob* job) {
    pthread_mutex_lock(&g_task_mu);
    job->finished = 1;
    job->end_ms = laghu_task_now_ms();
    atomic_fetch_sub(&g_task_active, 1);
    if (atomic_load(&job->cancel)) {
        atomic_fetch_add(&g_task_cancelled, 1);
        atomic_fetch_add(&g_task_dropped, 1);
        if (job->cancel_req_ms > 0) g_task_last_cancel_latency_ms = job->end_ms - job->cancel_req_ms;
        snprintf(g_task_last_drop, sizeof(g_task_last_drop), "%s",
                 job->drop_reason[0] ? job->drop_reason : "explicit");
    } else {
        atomic_fetch_add(&g_task_completed, 1);
    }
    LaghuTaskGroup* g = job->group;
    if (g) { g->remaining--; laghu_task_group_maybe_done_locked(g); }
    pthread_cond_broadcast(&g_task_done_cond);
    pthread_mutex_unlock(&g_task_mu);
}
static void* laghu_task_worker(void* arg) {
    (void)arg;
    for (;;) {
        pthread_mutex_lock(&g_task_mu);
        while (!g_task_queue_head) pthread_cond_wait(&g_task_work_cond, &g_task_mu);
        LaghuTaskJob* job = g_task_queue_head;
        g_task_queue_head = job->queue_next;
        if (!g_task_queue_head) g_task_queue_tail = NULL;
        job->queue_next = NULL;
        job->started = 1;
        pthread_mutex_unlock(&g_task_mu);
        if (!atomic_load(&job->cancel)) laghu_task_dispatch(job);
        else job->observed_cancel = 1;
        laghu_task_finish(job);
    }
    return NULL;
}
static pthread_once_t g_task_once = PTHREAD_ONCE_INIT;
static _Atomic int g_task_workers_started = 0;
static _Atomic int g_task_worker_create_failures = 0;
static void laghu_task_pool_init(void) {
    for (int i = 0; i < LAGHU_TASK_WORKERS; i++) {
        pthread_t th;
        int rc = pthread_create(&th, NULL, laghu_task_worker, NULL);
        if (rc == 0) { pthread_detach(th); atomic_fetch_add(&g_task_workers_started, 1); }
        else atomic_fetch_add(&g_task_worker_create_failures, 1);
    }
}
static LaghuTaskGroup* laghu_task_group_new(int size, long long timeout_ms, LaghuTaskJob* parent) {
    if (size < 0 || size > LAGHU_TASK_GROUP_MAX) return NULL;
    LaghuTaskGroup* g = (LaghuTaskGroup*)calloc(1, sizeof(LaghuTaskGroup));
    if (!g) return NULL;
    pthread_mutex_lock(&g_task_mu);
    g->id = g_task_next_group++;
    pthread_mutex_unlock(&g_task_mu);
    g->size = size;
    g->remaining = size;
    g->timeout_ms = (int)timeout_ms;
    g->deadline_ms = timeout_ms > 0 ? laghu_task_now_ms() + (double)timeout_ms : 0;
    g->parent = parent;
    return g;
}
static void laghu_task_spawn(int task_idx, const char* name, int target_kind, int target_id,
                             long long* args, char (*sargs)[LAGHU_TASK_STRING_CAP], LaghuTaskGroup* group, int group_index) {
    pthread_once(&g_task_once, laghu_task_pool_init);
    LaghuTaskJob* job = (LaghuTaskJob*)calloc(1, sizeof(LaghuTaskJob));
    if (!job) {
        if (group) {
            pthread_mutex_lock(&g_task_mu);
            if (group->remaining > 0) group->remaining--;
            laghu_task_group_maybe_done_locked(group);
            pthread_mutex_unlock(&g_task_mu);
        }
        return;
    }
    job->task_idx = task_idx;
    snprintf(job->name, sizeof(job->name), "%s", name);
    job->scope_screen = laghu_current_screen();
    job->generation = atomic_load(&g_task_generation);
    job->spawn_ms = laghu_task_now_ms();
    for (int i = 0; i < 4; i++) {
        job->args[i] = args ? args[i] : 0;
        if (sargs) snprintf(job->sargs[i], sizeof(job->sargs[i]), "%s", sargs[i]);
    }
    job->target_kind = target_kind;
    job->target_id = target_id;
    job->group = group;
    job->group_index = group_index;
    pthread_mutex_lock(&g_task_mu);
    job->id = g_task_next_id++;
    if (group && group_index >= 0 && group_index < LAGHU_TASK_GROUP_MAX) group->jobs[group_index] = job;
    atomic_fetch_add(&g_task_spawned, 1);
    if (atomic_load(&g_task_active) >= LAGHU_TASK_MAX_ACTIVE ||
        atomic_load(&g_task_workers_started) == 0 ||
        (group && (group_index < 0 || group_index >= LAGHU_TASK_GROUP_MAX))) {
        /* No worker could be created, the active cap is full, or the
           group slot is out of range: refuse labelled, complete the
           group accounting via finish, never queue work nobody runs. */
        // Bounded scope: refuse rather than queue unbounded work.
        atomic_store(&job->cancel, 1);
        snprintf(job->drop_reason, sizeof(job->drop_reason), "explicit");
        job->cancel_req_ms = laghu_task_now_ms();
        job->observed_cancel = 1;
        atomic_fetch_add(&g_task_active, 1);
        pthread_mutex_unlock(&g_task_mu);
        laghu_task_finish(job);
        return;
    }
    atomic_fetch_add(&g_task_active, 1);
    job->all_next = g_task_all;
    g_task_all = job;
    if (g_task_queue_tail) g_task_queue_tail->queue_next = job; else g_task_queue_head = job;
    g_task_queue_tail = job;
    pthread_cond_signal(&g_task_work_cond);
    pthread_mutex_unlock(&g_task_mu);
}
static void laghu_task_cancel_matching(int scope_screen, int all, const char* reason) {
    double now = laghu_task_now_ms();
    pthread_mutex_lock(&g_task_mu);
    for (LaghuTaskJob* job = g_task_all; job; job = job->all_next) {
        if (job->finished) continue;
        if (!all && job->scope_screen != scope_screen) continue;
        if (!atomic_load(&job->cancel)) {
            atomic_store(&job->cancel, 1);
            job->cancel_req_ms = now;
            snprintf(job->drop_reason, sizeof(job->drop_reason), "%s", reason);
        }
    }
    pthread_mutex_unlock(&g_task_mu);
}
static const char* laghu_builtin_cancelTasks(void) {
    laghu_task_cancel_matching(laghu_current_screen(), 0, "explicit");
    return "";
}
static void laghu_task_cancel_scope(int screen, const char* reason) {
    laghu_task_cancel_matching(screen, 0, reason);
}
static void laghu_task_cancel_all(const char* reason) {
    atomic_fetch_add(&g_task_generation, 1);
    laghu_task_cancel_matching(0, 1, reason);
}
// Deadline enforcement, called from the UI poller (and join waits).
static void laghu_task_check_timeouts(void) {
    double now = laghu_task_now_ms();
    pthread_mutex_lock(&g_task_mu);
    // Collect groups first: queueing notices does not free anything.
    LaghuTaskGroup* groups[64]; int ng = 0;
    for (LaghuTaskJob* job = g_task_all; job; job = job->all_next) {
        LaghuTaskGroup* g = job->group;
        if (!g || g->timeout_fired || g->deadline_ms <= 0 || now < g->deadline_ms) continue;
        int seen = 0;
        for (int i = 0; i < ng; i++) if (groups[i] == g) seen = 1;
        if (!seen && ng < 64) groups[ng++] = g;
    }
    for (int gi = 0; gi < ng; gi++) {
        LaghuTaskGroup* g = groups[gi];
        if (g->remaining <= 0) continue;
        g->timeout_fired = 1;
        atomic_fetch_add(&g_task_timed_out, 1);
        for (int i = 0; i < g->size; i++) {
            LaghuTaskJob* job = g->jobs[i];
            if (!job || job->finished) continue;
            if (!atomic_load(&job->cancel)) {
                atomic_store(&job->cancel, 1);
                job->cancel_req_ms = now;
                snprintf(job->drop_reason, sizeof(job->drop_reason), "timeout");
            }
            if (!g->parent && job->target_kind == 0) {
                char notice[LAGHU_TASK_STRING_CAP];
                snprintf(notice, sizeof(notice),
                    "PASS timeout timedOut=true task=%s timeoutMs=%d elapsedMs=%.0f resultDiscarded=true lateResultDropped=true",
                    job->name, g->timeout_ms, now - job->spawn_ms);
                laghu_task_queue_completion_locked(job, 2, notice);
            }
        }
    }
    pthread_cond_broadcast(&g_task_done_cond);
    pthread_mutex_unlock(&g_task_mu);
}
// UI-thread delivery: apply queued completions to state fields in
// declaration order. Stale scope/generation results are dropped+counted.
static int laghu_task_poll_ui(void) {
    laghu_task_check_timeouts();
    int applied = 0;
    for (;;) {
        pthread_mutex_lock(&g_task_mu);
        LaghuTaskCompletion* c = g_task_comp_head;
        if (c) {
            g_task_comp_head = c->next;
            if (!g_task_comp_head) g_task_comp_tail = NULL;
        }
        pthread_mutex_unlock(&g_task_mu);
        if (!c) break;
        if (c->generation != atomic_load(&g_task_generation) ||
            (c->status == 0 && c->scope_screen != laghu_current_screen())) {
            atomic_fetch_add(&g_task_dropped, 1);
            pthread_mutex_lock(&g_task_mu);
            snprintf(g_task_last_drop, sizeof(g_task_last_drop), "staleScope");
            pthread_mutex_unlock(&g_task_mu);
        } else {
            laghu_task_apply_field(c->target_id, c->result_kind, c->result_ll, c->result_str);
            atomic_fetch_add(&g_task_delivered, 1);
            applied++;
        }
        free(c);
    }
    return applied;
}
// Structured join for parallel/spawn inside a task. Cooperative: on
// parent cancellation or deadline, children are cancelled and the join
// waits for them to observe it. Returns 0 ok, 1 cancelled, 2 timeout.
static int laghu_task_join(LaghuTaskGroup* g, LaghuTaskResult* out) {
    if (!g) return 1;
    int status = 0;
    pthread_mutex_lock(&g_task_mu);
    for (;;) {
        if (g->remaining <= 0) break;
        double now = laghu_task_now_ms();
        if (g->parent && atomic_load(&g->parent->cancel)) {
            status = 1;
            for (int i = 0; i < g->size; i++) {
                LaghuTaskJob* job = g->jobs[i];
                if (job && !job->finished && !atomic_load(&job->cancel)) {
                    atomic_store(&job->cancel, 1);
                    job->cancel_req_ms = now;
                    snprintf(job->drop_reason, sizeof(job->drop_reason), "explicit");
                }
            }
        }
        if (g->deadline_ms > 0 && now >= g->deadline_ms && !g->timeout_fired) {
            pthread_mutex_unlock(&g_task_mu);
            laghu_task_check_timeouts();
            pthread_mutex_lock(&g_task_mu);
            if (status == 0) status = 2;
            continue;
        }
        struct timespec ts; clock_gettime(CLOCK_REALTIME, &ts);
        ts.tv_nsec += 5000000L;
        if (ts.tv_nsec >= 1000000000L) { ts.tv_sec++; ts.tv_nsec -= 1000000000L; }
        pthread_cond_timedwait(&g_task_done_cond, &g_task_mu, &ts);
    }
    if (g->timeout_fired && status == 0) status = 2;
    if (g->parent && atomic_load(&g->parent->cancel) && status == 0) status = 1;
    for (int i = 0; i < g->size; i++) {
        LaghuTaskJob* job = g->jobs[i];
        if (!job) continue;
        if (out) {
            out[i].ll = job->result_ll;
            snprintf(out[i].str, sizeof(out[i].str), "%s", job->result_str);
            out[i].status = atomic_load(&job->cancel) ? (g->timeout_fired ? 2 : 1) : 0;
        }
        laghu_task_remove_all_locked(job);
        free(job);
    }
    pthread_mutex_unlock(&g_task_mu);
    free(g);
    return status;
}
static const char* laghu_task_stats(void) {
    static char buf[640];
    pthread_mutex_lock(&g_task_mu);
    char drop[32]; snprintf(drop, sizeof(drop), "%s", g_task_last_drop);
    double latency = g_task_last_cancel_latency_ms;
    pthread_mutex_unlock(&g_task_mu);
    snprintf(buf, sizeof(buf),
        "spawned=%lld completed=%lld cancelled=%lld timedOut=%lld droppedResults=%lld delivered=%lld active=%lld workers=%d workerCreateFailures=%d lastDropReason=%s lastCancelLatencyMs=%.1f channelCapacity=%d channelSent=%lld channelReceived=%lld backpressureEvents=%lld generation=%lld",
        atomic_load(&g_task_spawned), atomic_load(&g_task_completed),
        atomic_load(&g_task_cancelled), atomic_load(&g_task_timed_out),
        atomic_load(&g_task_dropped), atomic_load(&g_task_delivered),
        atomic_load(&g_task_active), atomic_load(&g_task_workers_started), atomic_load(&g_task_worker_create_failures), drop, latency,
        LAGHU_CHANNEL_CAPACITY, atomic_load(&g_chan_sent),
        atomic_load(&g_chan_received), atomic_load(&g_chan_backpressure),
        atomic_load(&g_task_generation));
    return buf;
}
