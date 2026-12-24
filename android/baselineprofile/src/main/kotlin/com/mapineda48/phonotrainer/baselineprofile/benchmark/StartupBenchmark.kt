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
import com.mapineda48.phonotrainer.baselineprofile.awaitFullyDrawn
import com.mapineda48.phonotrainer.baselineprofile.awaitHome
import com.mapineda48.phonotrainer.baselineprofile.forgetDeviceLog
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
 * iteration kills the process after its setup, so it is a cold start. The measure block first waits for that report
 * in the device log ([awaitFullyDrawn]), touching nothing of the app, and only then looks for the shelf's cards on
 * screen ([awaitHome]): the cold starts in which the test's scroll came before the report took about a second longer
 * (decisions, the NFR-02 measurement entry), and [WaitScrollMetric] shows that none comes before it any more. Run:
 * `./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest` (`baselineprofile/README.md`).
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
      forgetDeviceLog()
    },
  ) {
    startActivityAndWait(launchIntent())
    awaitFullyDrawn()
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
 * The test's own scroll gestures while it waited for Home's cards, each traced in the test's process as
 * [Screen.WAIT_SCROLL_SECTION] (the gesture and UiAutomator's wait for it to settle): how many it made
 * (`waitScrollCount`), how many of them began before Home reported itself fully drawn
 * (`waitScrollBeforeFullDisplayCount`), and how long they ran before that report (`waitScrollBeforeFullDisplayMs`).
 * Only those fall inside the time to full display, where they would compete with the load it measures.
 */
@OptIn(ExperimentalMetricApi::class)
internal class WaitScrollMetric : TraceMetric() {
  override fun getMeasurements(captureInfo: CaptureInfo, traceSession: TraceProcessor.Session): List<Measurement> {
    val scrolls = traceSession.querySlices(Screen.WAIT_SCROLL_SECTION, packageName = null)
    val drawn = traceSession.querySlices(FULLY_DRAWN, packageName = captureInfo.targetPackageName).minOfOrNull { it.ts }
      ?: error("no \"$FULLY_DRAWN\" slice in the iteration's trace: Home did not report itself fully drawn")
    val before = scrolls.filter { it.ts < drawn }
    return listOf(
      Measurement("waitScrollCount", scrolls.size.toDouble()),
      Measurement("waitScrollBeforeFullDisplayCount", before.size.toDouble()),
      Measurement("waitScrollBeforeFullDisplayMs", before.sumOf { minOf(it.endTs, drawn) - it.ts } / NS_PER_MS),
    )
  }
}

/** The app's slice of `Activity.reportFullyDrawn` (the platform's name, which `StartupTimingMetric` reads too). */
private const val FULLY_DRAWN = "reportFullyDrawn() for %"

private const val NS_PER_MS = 1_000_000.0
