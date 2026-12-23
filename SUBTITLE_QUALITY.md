# Subtitle quality
Order: tracks inside the file → files beside it → speech recognition → translation. Human-made tracks are never replaced, and a machine translation is never used as the source for another.

## What was measured
Tested with Whisper **Tiny**, the smallest model, on 66 s of recorded English speech, because the larger models couldn't be downloaded here. This proves the pipeline, **not the quality you'll get**.
- Whisper sometimes skipped whole sentences. Fixed: the transcript is compared with detected speech and uncovered stretches are transcribed again. Over 12 runs, 84–96 % of the spoken words came back in order (average 93 %), with word counts matching the recording.
- Cues the model itself gives under 10 % confidence are dropped and that stretch is listened to again.
- Split-second fragments are merged; long lines break at commas or pauses.
- Matching an existing file to the film: see `BENCHMARKS.md`.
- Translation was tested against a mock that omits and echoes lines: every line was recovered. Hy-MT2 then translated five lines of dialogue in an automated run and passed the checks. **No Arabic reader has judged the quality**, beyond the owner reporting that Gemma 4 worked well on their PC. `docs/screenshots/21` shows shaping, mixed-direction text and punctuation rendered by libass, with hand-written Arabic.

## Automatic checks
Bad or overlapping times, overlong or too-brief lines, loops, phrases models invent in silence, pre-shaped Arabic letters, stray direction marks, wrong language, missing punctuation, omitted translations, uncovered speech. Uncertain lines are flagged in the editor for the person who generated them.

## To evaluate properly
Take one film with professional Arabic subtitles, generate from its audio, and have an Arabic reader score 100 random lines for meaning, naturalness and names. Machine output is not equal to professional subtitles.
