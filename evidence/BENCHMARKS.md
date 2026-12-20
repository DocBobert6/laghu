# Benchmarks summary

Device numbers are from a Pixel 10a unless marked host. Point samples are labelled. Full reports are in `reports/`.

UI-state gate, 10k items, 1,000 iterations: Laghu 48.0ms on 2026-12-18; latest saved run 66.7ms on 2026-12-19 (0.28.4). Idiomatic Kotlin on ART 348.1ms. Hand-optimised Kotlin with shallow snapshot and identity diff 46.4ms warm, which is parity. Laghu's claim is that the fast shape is the default, not that Kotlin cannot reach it. Gate step bisected 2026-12-19: 54.2ms was 0.17.2, 74.1ms was 0.21.0, and the SoA stored layout was the only gate-path change between them. Host replica, exact checksum, SoA about 1.6x AoS on this mutation-heavy workload. See GATE-BISECT.md. Version 0.28.3 adds the reclaim fix: column memcpy leaf copy and a pointer-identity diff fast path. Host gate harness, interleaved medians on a shared host, 102.8ms before and 91.9ms after, checksum 399537 both. Device runs on 2026-12-19: gate 66.0ms on 0.28.3, down from 71.5ms on 0.28.2, and 66.7ms on 0.28.4, 53 PASS and 0 FAIL.

Matched memory, same screens and data both sides: rest 92.6MB PSS Laghu, 94.6MB Kotlin. Animation 94.0MB Laghu after buffer pooling, 98.3MB Kotlin. Before pooling Laghu animation was 142.7MB. See defect log.

Frames: GPU canvas 120.1fps, p99 8.35ms, zero jank. Sustained 10s at 120.0fps, thermal status 0 before and after. Battery current readings are point samples, not drain.

Energy drain: 60s idle, animation, and fetch scenarios each showed -2500uAh, one gauge step. Indistinguishable at that length. No drain claim is made. A 10 minute plus run is owed.

Source size: five small apps, 8,959 bytes Laghu in 5 files, 30,100 bytes Kotlin/Compose in 15 files, ratio 3.36x. Same author wrote briefs and both sides. Bias labelled. Do not quote the ratio without the caveat. A cold run followed on 2026-12-18: ten fresh model sessions, five unseen briefs, Laghu source 10,247 bytes in 5 files against Kotlin/Compose 76,356 bytes in 33 files, 7.45x, with Laghu taking 4 to 8 checker runs to get clean where Kotlin mostly passed first try. Method and limits in TOKEN-COLD-RUN.md. Both halves belong in any quote. A Laghu-only re-run of the same five briefs followed: 12,738 bytes in 5 files against the first run's Kotlin figure, ratio 5.99x, with checker runs to check-clean down to 6 in total (pantry 1, river 2, trip 1, metronome 1, water 1) from 4 to 8 per brief. The Kotlin side was not re-run. Method and limits in TOKEN-COLD-RERUN.md.

Sizes: hello APK 62KB, Lab 263KB, library 111KB, tracker 107KB, browser 200MB of which nearly all is GeckoView. Engine startup 2,024ms, PSS 190MB one tab, 219MB five tabs, roughly 7MB per extra tab, main process point sample, child processes not summed.

Host numbers, labelled host: Slint minimal build took about 783s fresh and produced a 13.7MB stripped binary. Laghu checks are milliseconds. Different tools, different goals, the comparison is build weight only.

Save/restore: Kotlin 10k items x100 round trips about 259ms. Laghu single round trip about 3.4ms, x100 extrapolated, not directly measured. No win claimed there.

Collections, matched counts and checksums, Pixel 10a. Set: 5,000 adds took 1.927ms in Laghu 0.28.0, contains 0.434ms at 1.19 probes per contains. Kotlin HashSet median was 2.0ms for its set workload. Laghu 0.27.0 took 81.3ms for the adds when dedup was a linear scan. The Laghu Set keeps insertion order and structural sharing. HashSet offers neither, which cuts both ways when comparing.

Map: 10,000 entries, 10,100 gets in 0.921ms, 1.19 probes per get, checksum 149,985,000. Kotlin HashMap median 2.8ms, same checksum. Asymmetries are labelled in the Kotlin report. ART JIT state was not controlled, median of 5 after warmup on the Kotlin side, single run-all pass on the Laghu side.

Generic records: 10,000 records, checksum 49,995,000 both sides. Kotlin erased generics 0.8ms median. Laghu specialize-first clones 3ms elapsed in the Lab verdict. Kotlin wins that workload as measured.

Latest Lab run: version 0.28.4, 53 PASS, gate 66.7ms, 0 FAIL, gallery codes=84, saved in reports/ (2026-12-19). Its imeA11y applied counters are 0 in run-all with no typing; manual session recorded nonzero. Battery drain claim remains labelled pending a 10 minute plus drain run. The cold-contestant token run has happened; see TOKEN-COLD-RUN.md.
