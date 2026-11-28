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
server-contract 12), paired the way a learner pairs. `with_fake_computer.py` starts it (while Gradle builds) behind
the Gradle command and gives the tests its address and fresh pairing codes; no link ever reaches a site or the
owner's computer.

The journeys (`Journeys.kt`): the first launch (Welcome, Connect with the address typed, the first sync), cold start to
Home, Today's set with a lesson opened from a short's slip, one change across the clips opened from that slip (its page
in Learn, "Watch examples") and twenty swipes there, Home again. The swipes run in the change, not in Today's set:
Home makes the day's set as soon as one clip is on the phone (F-08-AC3), so during the first sync it may hold a single
short, while the change has a short in each of the twenty identical clips. Every wait is for something on screen
(test tags, never words), never a fixed delay.

The managed device is set up as a phone draws and animates: HWUI's drawing on (the ATD image turns it off) and the
animation scales left at 1 (`testOptions.animationsDisabled` is off for this module only; a scale found at 0 is set
to 1). The test's log prints what was found.

What each benchmark reports (`*-benchmarkData.json`), without (`NONE`) and with (`BASELINE_PROFILE`) the profile:

| Benchmark | Metrics |
| --- | --- |
| `StartupBenchmark` | `timeToInitialDisplayMs`; `timeToFullDisplayMs` once Home reports itself fully drawn |
| `FeedBenchmark` | `gfxFrameJankPercent`, `gfxFrameTime50thPercentileMs` … `99th` (from `dumpsys gfxinfo`) |
| `LessonBenchmark` | `lessonOpenFirstMs` (the first lesson of a process), `lessonOpenAgainFirstMs`: tap on the slip to the lesson's word |

## Running

From `android/`, one managed-device run at a time, inside the GMD lock (on Windows `python`, elsewhere `python3`;
write `./gradlew` on Windows too, the script runs `gradlew.bat`):

```sh
# Record the profile into app/src/main/generated/baselineProfiles/ (commit it)
python3 scripts/device-qa/gmd_lock.py -- python3 baselineprofile/with_fake_computer.py -- ./gradlew :app:generateBaselineProfile

# Measure: cold start to Home, frames while swiping and the lesson's opening, without and with the profile (each
# variant runs its own package: the benchmarks on this one, the generator on nonMinifiedQa)
python3 scripts/device-qa/gmd_lock.py -- python3 baselineprofile/with_fake_computer.py -- \
  ./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest
```

(`allDevices…` runs on every managed device of the build, which is the one `pixel9Api36`.)

The results are in `baselineprofile/build/outputs/managed_device_android_test_additional_output/benchmarkQa/pixel9Api36/`
(one `*-benchmarkData.json`, and a Perfetto trace per iteration). Regenerate the profile when a journey's code changes
much (a new screen on the start-up path, a new library on it); `decisions.md` records the numbers.

The harness's own tests: `python3 -m unittest discover -s baselineprofile`. `make android-check` runs them and
compiles both variants, which no other task of `check` builds.
