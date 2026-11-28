# `:baselineprofile`

The Baseline Profile generator and the start-up and feed benchmarks of architecture 21.6 (work-plan WP-19): a
`com.android.test` module (`phonotrainer.android.baselineprofile`) that drives `:app` as a black box with UiAutomator
and Macrobenchmark on the managed device `pixel9Api36`. It has two variants, both derived from `qa` by the
`androidx.baselineprofile` plugin:

| Variant | App build | Runs |
| --- | --- | --- |
| `nonMinifiedQa` | `qa` without R8, profileable | `BaselineProfileGenerator`: records the profile |
| `benchmarkQa` | `qa` as it ships (R8, resource shrinking), profileable | `StartupBenchmark`, `FeedBenchmark` |

Every journey runs against twenty clips synced from the host-side fake computer (`scripts/device-qa/host_computer.py`,
server-contract 12), paired the way a learner pairs. `with_fake_computer.py` starts it behind the Gradle command and
gives the tests its address and fresh pairing codes; no link ever reaches a site or the owner's computer.

## Running

From `android/`, one managed-device run at a time, inside the GMD lock (on Windows `python`, elsewhere `python3`;
write `./gradlew` on Windows too, the script runs `gradlew.bat`):

```sh
# Record the profile into app/src/main/generated/baselineProfiles/ (commit it)
python3 scripts/device-qa/gmd_lock.py -- python3 baselineprofile/with_fake_computer.py -- ./gradlew :app:generateBaselineProfile

# Measure: cold start to Home and frames while swiping, without and with the profile (the plugin runs only the
# Macrobenchmark tests on this variant, and only the generator on nonMinifiedQa)
python3 scripts/device-qa/gmd_lock.py -- python3 baselineprofile/with_fake_computer.py -- \
  ./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest
```

(`allDevices…` runs on every managed device of the build, which is the one `pixel9Api36`.)

The results are in `baselineprofile/build/outputs/managed_device_android_test_additional_output/benchmarkQa/pixel9Api36/`
(one `*-benchmarkData.json`, and a Perfetto trace per iteration). Regenerate the profile when a journey's code changes
much (a new screen on the start-up path, a new library on it); `decisions.md` records the numbers.

The harness's own tests: `python3 -m unittest discover -s baselineprofile`.
