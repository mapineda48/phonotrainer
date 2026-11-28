// The Baseline Profile generator and the start-up and feed benchmarks (architecture 21.6, work-plan WP-19): UiAutomator
// and Macrobenchmark drive :app's `nonMinifiedQa` and `benchmarkQa` builds on the managed device, against the
// host-side fake computer (README.md in this folder says how to run them).
plugins {
  id("phonotrainer.android.baselineprofile")
}

android {
  namespace = "com.mapineda48.phonotrainer.baselineprofile"
}
