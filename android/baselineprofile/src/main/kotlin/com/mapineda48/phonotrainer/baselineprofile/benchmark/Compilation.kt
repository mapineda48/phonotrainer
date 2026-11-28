package com.mapineda48.phonotrainer.baselineprofile.benchmark

import androidx.benchmark.macro.BaselineProfileMode
import androidx.benchmark.macro.CompilationMode

/**
 * The two states every benchmark compares (work-plan WP-19: NFR-02 "with and without the Baseline Profile"):
 * - [NONE]: no ahead-of-time compilation, what a sideloaded APK runs before ART's background compilation, had it no
 *   profile installer;
 * - [BASELINE_PROFILE]: the APK's profile compiled in (the committed one and those the libraries ship), as
 *   `androidx.profileinstaller` leaves a sideloaded install; `Require` fails the run when the APK carries no profile,
 *   so a missing profile cannot pass as a measurement.
 */
enum class Compilation(val mode: CompilationMode) {
  NONE(CompilationMode.None()),
  BASELINE_PROFILE(CompilationMode.Partial(BaselineProfileMode.Require)),
}
