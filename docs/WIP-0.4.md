# 0.4.0-beta: where the work stands (delete before release)

Branch `watch-choice`. Nothing here is released; `main` and v0.3.0-beta are untouched.

Done, tests pass: host rules, approval and lobby; four ways to watch; own-copy check; small-disk streaming; library
without the host; path choice, fallback and connection test; the whole interface; browser tests (watch, party,
subtitles, ratings, navigation); a crash and a freeze from older versions fixed.

In progress: `tests/stress.py`, 20 people in separate networks. Last change (urgent pieces upgraded in flight, home
network bypasses the internet limits) passed the engine test but the 20-person run was stopped before it finished.
Run: `python3 tests/stress.py 20 10 100`, then `20 10 50`, and a 4K-rate run `5 50 200`.

Left: rerun all tests after that change; docs, version, notices; Windows build and lifecycle checks; CI; merge;
release; copy the installer to Downloads; final report; then shut down the PC (asked for, last step).
