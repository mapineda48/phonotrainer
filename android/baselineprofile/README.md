# `:baselineprofile`

The Baseline Profile generator and the start-up and feed benchmarks of architecture 21.6 (work-plan WP-19): a
`com.android.test` module (`phonotrainer.android.baselineprofile`) that drives `:app` as a black box with UiAutomator
and Macrobenchmark on the managed device `pixel9Api36`. It has two variants, both derived from `qa` by the
`androidx.baselineprofile` plugin:

| Variant | App build | Runs |
| --- | --- | --- |
| `nonMinifiedQa` | `qa` without R8, profileable | `BaselineProfileGenerator`: records the profile |
| `benchmarkQa` | `qa` as it ships (R8, resource shrinking), profileable | `StartupBenchmark`, `FeedBenchmark`, `LessonBenchmark` |

Every journey runs against twenty clips synced from the host-side fake computer (`scripts/device-qa/host_computer.py`,
server-contract 12), paired the way a learner pairs. The module's device test tasks start it on this computer, as
`:qasmoke`'s do (build-logic `HostComputer.kt`, with `HostComputerSetup.BASELINE_PROFILE`): it starts while the
emulator boots, seeds its clip, adds nineteen copies of its media through its web API (analyses of 0.2 s) and gives
the tests its address, fresh pairing codes and how long to wait for them (the instrumentation arguments
`hostComputer` and `hostComputerTimeoutMs`); no link ever reaches a site or the owner's computer. It needs Python with
the repository's virtual environment, as `:qasmoke` does (`android/README.md`).

The journeys (`Journeys.kt`): the first launch (Welcome, Connect with the address typed, the first sync), cold start to
Home, Today's set with a lesson opened from a short's slip, one change across the clips opened from that slip (its page
in Learn, "Watch examples") and twenty swipes there, Home again. The swipes run in the change, not in Today's set:
Home makes the day's set as soon as one clip is on the phone (F-08-AC3), so during the first sync it may hold a single
short, while the change has a short in each of the twenty identical clips. Every wait is for something on screen
(test tags, never words), never a fixed delay; a swipe the emulator dropped (the position unchanged 5 s later) is made
again.

The managed device is set up as a phone draws and animates: HWUI's drawing on (the ATD image turns it off) and the
animation scales left at 1 (`testOptions.animationsDisabled` is off for this module only; a scale found at 0 is set
to 1). The test's log prints what was found.

What each benchmark reports (`*-benchmarkData.json`), without (`NONE`) and with (`BASELINE_PROFILE`) the profile:

| Benchmark | Metrics |
| --- | --- |
| `StartupBenchmark` | `timeToInitialDisplayMs`; `timeToFullDisplayMs`, once Home reports itself fully drawn (its catalogue read and its shelf's cards there, nothing else); `waitScrollCount`, `waitScrollBeforeFullDisplayCount` and `waitScrollBeforeFullDisplayMs`: the test's own scroll gestures while it waits for the cards, and those that began before the report, inside that time (the block waits for the report in the device log, ActivityTaskManager's "Fully drawn" line, before it looks at Home, so they read 0) |
| `FeedBenchmark` | `gfxFrameJankPercent`, `gfxFrameTime50thPercentileMs` … `99th` (from `dumpsys gfxinfo`); `swipeToSoundMs` (SC-08, sampled: P50 … P99 over every swipe), `swipesWithoutSoundCount` (left before their sound) and `swipesUnheardAtTraceEndCount` (the last swipe still waiting for its sound when the trace ended, which `swipeToSoundMs` cannot hold: it should read 0); `captionLagAbsMs` (SC-09's player side, sampled over every read of the captions' clock), `captionLagMaxAbsMs`, `captionLagMeanMs` |
| `LessonBenchmark` | `lessonOpenFirstMs` (the first lesson of a process), `lessonOpenAgainFirstMs`: tap on the slip to the lesson's word |

SC-08 and SC-09 come from the marks the app's feed player writes to the trace while it is recorded (`:core:player`'s
`FeedTrace`: the section `PhonoSwipeToSound` from a swipe's settle to its short's sound, the counter
`PhonoCaptionLagMs` at each read of the captions' clock); a black box cannot see when a sound starts. The names are
copied in `FeedTraceNames`, with nothing to link them to the app's: an iteration whose trace has no section or no
counter value fails, so a renamed mark never reads as a perfect result. The caption lag compares the captions' clock
with the audio clock; it leaves out the frame that draws the highlight and the audio output's own latency.

## Running

From `android/`, one managed-device run at a time, inside the GMD lock (on Windows `python`, elsewhere `python3`;
write `./gradlew` on Windows too, the script runs `gradlew.bat`):

```sh
# Record the profile into app/src/main/generated/baselineProfiles/ (commit it)
python3 scripts/device-qa/gmd_lock.py -- ./gradlew :app:generateBaselineProfile

# Measure: cold start to Home, the feed while swiping and the lesson's opening, without and with the profile (each
# variant runs its own package: the benchmarks on this one, the generator on nonMinifiedQa)
python3 scripts/device-qa/gmd_lock.py -- ./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest
```

(`allDevices…` runs on every managed device of the build, which is the one `pixel9Api36`; one benchmark alone with
`-Pandroid.testInstrumentationRunnerArguments.class=com.mapineda48.phonotrainer.baselineprofile.benchmark.<Class>`.)

The results are in `baselineprofile/build/outputs/managed_device_android_test_additional_output/benchmarkqa/pixel9Api36/`
(one `*-benchmarkData.json`, and a Perfetto trace per iteration). Regenerate the profile when a journey's code changes
much (a new screen on the start-up path, a new library on it); `decisions.md` records the numbers.

Nothing else builds this module: `make android-check` and CI's build job compile both variants. The harness's own
tests are build-logic's `HostComputerTest`, which run with `./gradlew check`.
