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
 * The feed while swiping, on the `benchmarkQa` build, without and with the Baseline Profile ([Compilation]): NFR-02's
 * "≥ 95 % of frames on time during swipes", SC-08's swipe to sound and SC-09's caption lag. Each iteration opens
 * Today's set from Home and, from its short, one change across the twenty clips ([openChangeFeed]; not measured),
 * then swipes ten times between that change's shorts ([swipeShorts]), one clip's media after another, back and forth
 * from where the last iteration left the change. The block ends when the tenth swipe settles, not when its short
 * sounds (a black box cannot see the sound), so that swipe's section is whole only if its sound comes while the trace
 * still records: one that does not is counted apart ([SwipeToSoundMetric]'s `swipesUnheardAtTraceEndCount`).
 *
 * The frames are read from `dumpsys gfxinfo` (`jankyFrameCount` of `totalFrameCount`, and the frame-time
 * percentiles): `FrameTimingMetric` reads SurfaceFlinger's frame timeline, which the managed emulator does not record
 * ("Observed no expect/actual slices in trace"). SC-08 and SC-09 come from the marks the app's feed player writes to
 * the trace ([SwipeToSoundMetric], [CaptionLagMetric]). No start-up mode: a cold one would kill the process between
 * the setup and the swipes.
 */
@OptIn(ExperimentalMetricApi::class)
@RunWith(Parameterized::class)
class FeedBenchmark(private val compilation: Compilation) {
  @get:Rule
  val rule = MacrobenchmarkRule()

  @Test
  fun swipeShorts() = rule.measureRepeated(
    packageName = AppTags.APP,
    metrics = listOf(FrameTimingGfxInfoMetric(), SwipeToSoundMetric(), CaptionLagMetric()),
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
    /** Ten iterations of ten swipes: a hundred swipes for SC-08's p90 in each mode (SC-08 asks for fifty). */
    const val ITERATIONS = 10
    const val SWIPES = 10

    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun compilations(): List<Compilation> = Compilation.entries
  }
}
