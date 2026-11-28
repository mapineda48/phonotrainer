package com.mapineda48.phonotrainer.baselineprofile.benchmark

import androidx.benchmark.macro.ExperimentalMetricApi
import androidx.benchmark.macro.FrameTimingGfxInfoMetric
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import com.mapineda48.phonotrainer.baselineprofile.AppTags
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary.afterInstall
import com.mapineda48.phonotrainer.baselineprofile.awaitHome
import com.mapineda48.phonotrainer.baselineprofile.launchIntent
import com.mapineda48.phonotrainer.baselineprofile.openChangeFeed
import com.mapineda48.phonotrainer.baselineprofile.openTodaysSet
import com.mapineda48.phonotrainer.baselineprofile.swipeShorts
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/**
 * NFR-02's "≥ 95 % of frames on time during swipes", on the `benchmarkQa` build, without and with the Baseline Profile
 * ([Compilation]). Each iteration opens Today's set from Home and, from its short, one change across the twenty clips
 * ([openChangeFeed]; not measured), then swipes ten times between that change's shorts ([swipeShorts]), one clip's
 * media after another, back and forth from where the last iteration left the change.
 *
 * The frames are read from `dumpsys gfxinfo` (`jankyFrameCount` of `totalFrameCount`, and the frame-time
 * percentiles): `FrameTimingMetric` reads SurfaceFlinger's frame timeline, which the managed emulator does not record
 * ("Observed no expect/actual slices in trace"). No start-up mode: a cold one would kill the process between the setup
 * and the swipes.
 */
@OptIn(ExperimentalMetricApi::class)
@RunWith(Parameterized::class)
class FeedBenchmark(private val compilation: Compilation) {
  @get:Rule
  val rule = MacrobenchmarkRule()

  @Test
  fun swipeShorts() = rule.measureRepeated(
    packageName = AppTags.APP,
    metrics = listOf(FrameTimingGfxInfoMetric()),
    compilationMode = compilation.mode,
    iterations = ITERATIONS,
    setupBlock = {
      afterInstall()
      pressHome()
      startActivityAndWait(launchIntent())
      awaitHome()
      openTodaysSet()
      openChangeFeed()
    },
  ) {
    swipeShorts(SWIPES)
  }

  companion object {
    const val ITERATIONS = 8
    const val SWIPES = 10

    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun compilations(): List<Compilation> = Compilation.entries
  }
}
