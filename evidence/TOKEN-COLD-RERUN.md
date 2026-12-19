# Cold token re-run, 2026-12-18

A re-run of the cold run in TOKEN-COLD-RUN.md, same five briefs:
pantry list, river gauge with background refresh and budget,
trip form, metronome canvas, water reminder. Fresh sessions,
Laghu side only. The Kotlin figure below is carried over from
the first run, not re-measured.

Source written to check-clean, all five briefs:

Laghu: 12,738 bytes in 5 files, about 3,185 tokens at chars/4.
Kotlin/Compose, first run: 76,356 bytes in 33 files, about
19,089 tokens. Ratio 5.99x on source size, down from 7.45x in
the first run (10,247 Laghu bytes). The Laghu source got
bigger. That half of the result moved the wrong way and it is
stated here plainly.

Fix iterations moved the other way, and by a lot. Checker runs
to check-clean per brief: pantry 1, river 2, trip 1,
metronome 1, water 1. Total 6 across five briefs. In the first
run Laghu attempts took 4 to 8 checker runs per brief, because
contestants spent runs discovering syntax from error messages.
That discovery cost is mostly gone in this re-run. The trade
is visible in the numbers: somewhat larger source, far fewer
fix loops to get it clean.

Limits, stated plainly. Same model family as the first run.
Token counts are chars/4 estimates of source written, not
platform token counts of the whole session. The Kotlin side
was not re-run, so the 5.99x ratio compares this Laghu re-run
against the first run's Kotlin source; a fresh Kotlin run
could move it either way. The briefs are the same five as the
first run, so brief difficulty is held constant, but they are
no longer unseen by the project. Functional completeness was
judged from source, not run on a device.

The honest claim from this re-run: Laghu source for the same
briefs was about 6x smaller than the Kotlin source from the
first run, and getting it check-clean took 6 checker runs in
total where the first run took 4 to 8 per brief. Both halves
belong in any quote, along with the carried-over Kotlin
figure.
