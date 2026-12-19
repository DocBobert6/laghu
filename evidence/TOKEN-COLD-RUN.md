# Cold token run, 2026-12-18

Five briefs written for this run, unseen by the contestants:
pantry list, river gauge with background refresh and budget,
trip form, metronome canvas, water reminder. Ten fresh model
sessions, one per brief per language, no shared context.
Laghu contestants got the cookbook, error-code reference, and
the hello example, nothing else. Kotlin contestants got the
brief only. Checker cap was 8 runs per attempt.

Source written to check-clean, all five briefs:

Laghu: 10,247 bytes in 5 files, about 2,562 tokens at
chars/4. Kotlin/Compose: 76,356 bytes in 33 files, about
19,089 tokens. Ratio 7.45x on source size.

Fix iterations tell the other half. Laghu attempts took 4 to
8 checker runs to get clean. The cookbook does not cover
enough surface yet, and contestants spent runs discovering
syntax from error messages. Kotlin attempts mostly compiled
or classified clean on the first kotlinc run, because the
model already knows Kotlin from training. That asymmetry is
real and it is the point of a cold run: a new language starts
with no training data behind it.

Limits, stated plainly. Same model family both sides. Token
counts are chars/4 estimates of source written, not platform
token counts of the whole session. Kotlin checking was
kotlinc against android.jar with Compose errors classified,
not a full Gradle build. Functional completeness was judged
from source, not run on a device.

The honest claim from this run: Laghu source for the same
briefs was about 7.5x smaller, and getting it check-clean
took more iterations because the documentation, not the
language surface, is thin. Both halves belong in any quote.
