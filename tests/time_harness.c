/* Wall-clock intrinsic host vectors (0.29.0, Clock Phase 0): the C
   fallback path (no JVM bound) must honour the DST policy in the
   zone named by TZ: spring-forward gap advances to the first valid
   minute, fall-back overlap fires once on the first occurrence.
   argv: zone-name springDay springHour springMinute expectMinute
         fallDay fallHour fallMinute
   Days are local epoch days. Linked against generated native.c. */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include LAGHU_NATIVE_C
static int failures = 0;
static void expect(const char* what, long long got, long long want) {
    if (got != want) { printf("FAIL %s got=%lld want=%lld\n", what, got, want); failures++; }
    else printf("ok %s = %lld\n", what, got);
}
int main(int argc, char** argv) {
    if (argc != 9) { printf("usage: time_harness zone springDay springHour springMinute expectMinute fallDay fallHour fallMinute\n"); return 2; }
    tzset();
    long long springDay = atoll(argv[2]), sh = atoll(argv[3]), sm = atoll(argv[4]);
    long long expectMinute = atoll(argv[5]);
    long long fallDay = atoll(argv[6]), fh = atoll(argv[7]), fm = atoll(argv[8]);
    long long spring = laghu_builtin_localEpochMs(springDay, sh, sm);
    expect("spring gap advances to first valid minute (day)",
           laghu_builtin_epochLocalDay(spring), springDay);
    expect("spring gap advances to first valid minute (minute)",
           laghu_builtin_epochLocalMinute(spring), expectMinute);
    long long fall = laghu_builtin_localEpochMs(fallDay, fh, fm);
    expect("fall overlap day", laghu_builtin_epochLocalDay(fall), fallDay);
    expect("fall overlap minute", laghu_builtin_epochLocalMinute(fall), fh * 60 + fm);
    /* First occurrence: one hour earlier must NOT read the same wall
       minute on the same day (that would mean we picked the second). */
    long long prevMinute = laghu_builtin_epochLocalMinute(fall - 3600000);
    long long prevDay = laghu_builtin_epochLocalDay(fall - 3600000);
    if (prevDay == fallDay && prevMinute == fh * 60 + fm) {
        printf("FAIL fall overlap picked second occurrence\n"); failures++;
    } else printf("ok fall overlap is first occurrence\n");
    /* Round-trip an ordinary time. */
    long long ordinary = laghu_builtin_localEpochMs(springDay + 30, 7, 30);
    expect("ordinary round-trip day", laghu_builtin_epochLocalDay(ordinary), springDay + 30);
    expect("ordinary round-trip minute", laghu_builtin_epochLocalMinute(ordinary), 450);
    if (laghu_builtin_nowEpochMs() < 1700000000000LL) { printf("FAIL nowEpochMs implausible\n"); failures++; }
    else printf("ok nowEpochMs plausible\n");
    if (failures) printf("TIME HARNESS FAIL %d\n", failures); else printf("TIME HARNESS PASS\n");
    if (!failures) printf("zone=%s\n", argv[1]);
    return failures ? 1 : 0;
}
