package com.mapineda48.phonotrainer.baselineprofile.benchmark

import androidx.benchmark.macro.ExperimentalMetricApi
import androidx.benchmark.macro.TraceSectionMetric
import androidx.benchmark.macro.junit4.MacrobenchmarkRule
import com.mapineda48.phonotrainer.baselineprofile.AppTags
import com.mapineda48.phonotrainer.baselineprofile.Screen
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary.afterInstall
import com.mapineda48.phonotrainer.baselineprofile.awaitHome
import com.mapineda48.phonotrainer.baselineprofile.closeLesson
import com.mapineda48.phonotrainer.baselineprofile.launchIntent
import com.mapineda48.phonotrainer.baselineprofile.openLessonTimed
import com.mapineda48.phonotrainer.baselineprofile.openTodaysSet
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/**
 * NFR-02's "lesson opens ≤ 500 ms", on the `benchmarkQa` build, without and with the Baseline Profile ([Compilation]):
 * the time from the tap on a short's slip until its lesson shows its word, traced by this test around the tap and the
 * wait ([Screen.timed]) and read with `TraceSectionMetric` from the test's own process. Each iteration starts a new
 * process and opens Today's set (not measured), so [FIRST] is the first lesson of its process, the case the profile is
 * for; the lesson is then closed and opened again ([AGAIN]), with its code run once already.
 *
 * The test sees the lesson through accessibility events, which trail the app's frames by up to one of Compose's 100 ms
 * event windows: each value is an upper bound of the time to the frame that showed the word.
 */
@OptIn(ExperimentalMetricApi::class)
@RunWith(Parameterized::class)
class LessonBenchmark(private val compilation: Compilation) {
  @get:Rule
  val rule = MacrobenchmarkRule()

  @Test
  fun openLesson() = rule.measureRepeated(
    packageName = AppTags.APP,
    metrics = listOf(FIRST, AGAIN).map { section ->
      TraceSectionMetric(section, TraceSectionMetric.Mode.First, label = section, targetPackageOnly = false)
    },
    compilationMode = compilation.mode,
    iterations = ITERATIONS,
    setupBlock = {
      afterInstall()
      killProcess()
      startActivityAndWait(launchIntent())
      awaitHome()
      openTodaysSet()
    },
  ) {
    openLessonTimed(FIRST)
    closeLesson()
    openLessonTimed(AGAIN)
    closeLesson()
  }

  companion object {
    const val ITERATIONS = 15

    /** The trace sections; the metrics add the mode: `lessonOpenFirstMs`, `lessonOpenAgainFirstMs`. */
    const val FIRST = "lessonOpen"
    const val AGAIN = "lessonOpenAgain"

    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun compilations(): List<Compilation> = Compilation.entries
  }
}
