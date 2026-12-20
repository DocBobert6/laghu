# Gate step bisect, 2026-12-19

Question: saved Lab runs step from gate10k 54.2ms to 74.1ms. What changed?

## The two runs

- 54.2ms: report 2026-12-18 15:25, Lab 0.17.2.
- 74.1ms: report 2026-12-18 17:22, Lab 0.21.0.
- Every saved run after that sits at 69.9 to 74.3ms, so it is a step, not drift.
- Checksum 399537 and copiedNodes 300000 are identical in both, so the work is the same.

## What changed between them

0.18.0 added the Library app. 0.19.0 added canvas buffer pooling and trim.
0.20.0 added Tracker and form factors. None of those touch the gate path,
which is native persistent-vector set, diff, and get over a local list.

0.21.0 changed exactly that path: List<Record> leaves became SoA columns
(one array per field plus materialized row views) instead of AoS row pointers.

## Host replica

A standalone C replica of the gate workload, both layouts, exact item
construction from the Lab source, checksum 399537 in both forms, 9 reps
interleaved on a shared host, so treat the numbers as ratios, not absolutes:

- AoS median about 56.5ms.
- SoA median about 90.9ms.
- Ratio about 1.6x. A second run gave about 1.8x. Host noise is real;
  the direction and rough size match the device step of 1.37x.

## Why SoA loses here

Each set copies the leaf path. An AoS leaf copy retains 32 row pointers in a
272-byte node. A SoA leaf copy retains 32 title strings and 32 row views,
copies three field columns, and zeroes a 1040-byte node. The gate does
100,000 sets and copies 300,000 nodes, so that per-copy cost dominates.
Diff also compares fields per slot instead of row pointer identity.

Column storage still wins the scan it was built for: the stored-SoA verdict
on device measured column scan 0.041ms against AoS scan 0.086ms over the
same rows. The gate is mutation-heavy, so it pays the other side of the trade.

## Conclusion

The step is the 0.21.0 SoA stored layout, not phone conditions. The dated
range in the README stays, now with a cause. Reclaiming gate time without
losing column scans is future work: cheaper leaf copy (column memcpy plus
retain only what changed) and a pointer-identity fast path in diff are the
obvious candidates, unmeasured until built.
