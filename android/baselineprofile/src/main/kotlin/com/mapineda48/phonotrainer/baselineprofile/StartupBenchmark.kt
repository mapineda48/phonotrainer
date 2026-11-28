package com.mapineda48.phonotrainer.baselineprofile

import androidx.benchmark.macro.StartupMode
import androidx.benchmark.macro.StartupTimingMetric
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary.afterInstall
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/**
 * NFR-02's cold start to an interactive Home with twenty clips, on the `benchmarkQa` build (`qa` as it ships, R8 on),
 * without and with the Baseline Profile ([Compilation]): `timeToInitialDisplayMs` is the first frame after the splash
 * (which stays until the settings are read, architecture 16.5), `timeToFullDisplayMs` the app's `reportFullyDrawn`.
 * Each iteration kills the process after its setup, so it is a cold start; the measure block ends when the "Your clips"
 * shelf is on screen. Run: `./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest` (README.md in this folder).
 */
@RunWith(Parameterized::class)
class StartupBenchmark(private val compilation: Compilation) {
  @get:Rule
  val rule = MacrobenchmarkRule()

  @Test
  fun coldStartToHome() = rule.measureRepeated(
    packageName = AppTags.APP,
    metrics = listOf(StartupTimingMetric()),
    compilationMode = compilation.mode,
    startupMode = StartupMode.COLD,
    iterations = ITERATIONS,
    setupBlock = {
      afterInstall()
      pressHome()
    },
  ) {
    startActivityAndWait(launchIntent())
    awaitHome()
  }

  companion object {
    /** Enough cold starts for a median that moves by less than the difference it shows (decisions.md). */
    const val ITERATIONS = 20

    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun compilations(): List<Compilation> = Compilation.entries
  }
}
