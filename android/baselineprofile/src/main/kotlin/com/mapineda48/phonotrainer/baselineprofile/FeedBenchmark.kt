package com.mapineda48.phonotrainer.baselineprofile

import androidx.benchmark.macro.FrameTimingMetric
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary.afterInstall
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/**
 * NFR-02's "≥ 95 % of frames on time during swipes", on the `benchmarkQa` build, without and with the Baseline Profile
 * ([Compilation]). Each iteration opens Today's set from Home (not measured), then swipes ten times back and forth
 * between the set's shorts and its first question ([swipeShorts]), so every iteration sees the same pages.
 * `frameOverrunMs` is how late each frame was against its deadline (negative: on time); its P95 at or under zero means
 * at least 95 % of the frames were on time.
 *
 * No start-up mode: a cold one would kill the process between the setup and the swipes.
 */
@RunWith(Parameterized::class)
class FeedBenchmark(private val compilation: Compilation) {
  @get:Rule
  val rule = MacrobenchmarkRule()

  @Test
  fun swipeShorts() = rule.measureRepeated(
    packageName = AppTags.APP,
    metrics = listOf(FrameTimingMetric()),
    compilationMode = compilation.mode,
    iterations = ITERATIONS,
    setupBlock = {
      afterInstall()
      pressHome()
      startActivityAndWait(launchIntent())
      awaitHome()
      openTodaysSet()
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
