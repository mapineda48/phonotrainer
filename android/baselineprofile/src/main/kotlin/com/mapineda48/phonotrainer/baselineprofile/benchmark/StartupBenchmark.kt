package com.mapineda48.phonotrainer.baselineprofile.benchmark

import androidx.benchmark.macro.ExperimentalMetricApi
import androidx.benchmark.macro.StartupMode
import androidx.benchmark.macro.StartupTimingMetric
import androidx.benchmark.macro.TraceMetric
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import androidx.benchmark.traceprocessor.TraceProcessor
import com.mapineda48.phonotrainer.baselineprofile.AppTags
import com.mapineda48.phonotrainer.baselineprofile.Screen
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary.afterInstall
import com.mapineda48.phonotrainer.baselineprofile.awaitHome
import com.mapineda48.phonotrainer.baselineprofile.launchIntent
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/**
 * NFR-02's cold start to an interactive Home with twenty clips, on the `benchmarkQa` build (`qa` as it ships, R8 on),
 * without and with the Baseline Profile ([Compilation]): `timeToInitialDisplayMs` is the first frame after the splash
 * (which stays until the settings are read, architecture 16.5), `timeToFullDisplayMs` the app's `reportFullyDrawn`,
 * which Home reports once its catalogue is read and its shelf's cards are there (and waits for nothing else). Each
 * iteration kills the process after its setup, so it is a cold start; the measure block ends when the shelf's cards are
 * on screen, after that report. It waits without scrolling while Home loads, but for the scrolls that bring the
 * shelf's block into view, which [WaitScrollMetric] counts. Run: `./gradlew
 * :baselineprofile:allDevicesBenchmarkQaAndroidTest` (`baselineprofile/README.md`).
 */
@OptIn(ExperimentalMetricApi::class)
@RunWith(Parameterized::class)
class StartupBenchmark(private val compilation: Compilation) {
  @get:Rule
  val rule = MacrobenchmarkRule()

  @Test
  fun coldStartToHome() = rule.measureRepeated(
    packageName = AppTags.APP,
    metrics = listOf(StartupTimingMetric(), WaitScrollMetric()),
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
    /** Twenty cold starts: on the emulator the two medians stand far further apart than either one's spread. */
    const val ITERATIONS = 20

    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun compilations(): List<Compilation> = Compilation.entries
  }
}

/**
 * The test's own scrolling while it waited for Home's cards, each scroll traced in the test's process as
 * [Screen.WAIT_SCROLL_SECTION]: how many times it scrolled (`waitScrollCount`) and for how long in all
 * (`waitScrollMs`). Those gestures fall inside the time to full display and compete with the load it measures, so the
 * timings come with them.
 */
@OptIn(ExperimentalMetricApi::class)
internal class WaitScrollMetric : TraceMetric() {
  override fun getMeasurements(captureInfo: CaptureInfo, traceSession: TraceProcessor.Session): List<Measurement> {
    val scrolls = traceSession.querySlices(Screen.WAIT_SCROLL_SECTION, packageName = null)
    return listOf(
      Measurement("waitScrollCount", scrolls.size.toDouble()),
      Measurement("waitScrollMs", scrolls.sumOf { it.dur.coerceAtLeast(0) } / NS_PER_MS),
    )
  }
}

private const val NS_PER_MS = 1_000_000.0
