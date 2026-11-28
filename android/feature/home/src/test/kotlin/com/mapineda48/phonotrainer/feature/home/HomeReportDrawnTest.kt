package com.mapineda48.phonotrainer.feature.home

import androidx.activity.FullyDrawnReporter
import androidx.activity.FullyDrawnReporterOwner
import androidx.activity.compose.LocalFullyDrawnReporterOwner
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createComposeRule
import com.google.common.truth.Truth.assertThat
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * NFR-02's "interactive Home" (architecture 21.6): the activity reports itself fully drawn once Home's catalogue is
 * read and the shelf's cards are there ([HomeRules.fullyDrawn]). The reporter here runs its report at once; an
 * activity's waits for the next frame, which Robolectric never draws, so the activity's own reporter would never fire.
 * At once, a condition dropped and registered again on a change of the state would be reported before it is met.
 */
@RunWith(RobolectricTestRunner::class)
class HomeReportDrawnTest {
  @get:Rule
  val compose = createComposeRule()

  private var reports = 0
  private val owner = object : FullyDrawnReporterOwner {
    override val fullyDrawnReporter = FullyDrawnReporter({ it.run() }) { reports++ }
  }

  private val holder = mutableStateOf(HomeUiState())
  private var state by holder

  private fun showHome() {
    compose.setContent {
      CompositionLocalProvider(LocalFullyDrawnReporterOwner provides owner) { ReportHomeDrawn(holder) }
    }
    compose.waitForIdle()
  }

  private fun becomes(next: HomeUiState) {
    state = next
    compose.waitForIdle()
  }

  @Test
  fun homeIsFullyDrawnOnceItsCatalogueIsReadAndItsShelfHasItsCards() {
    showHome()
    assertThat(state.catalogue).isEqualTo(HomeCatalogue.Loading)
    assertThat(reports).isEqualTo(0)

    // The catalogue is read, but the shelf still waits for its clips' details.
    becomes(state.copy(catalogue = HomeCatalogue.Ready(total = 20, onPhone = 20)))
    assertThat(reports).isEqualTo(0)

    becomes(state.copy(shelf = HomeSamples.populated.shelf))
    assertThat(reports).isEqualTo(1)
    assertThat(owner.fullyDrawnReporter.isFullyDrawnReported).isTrue()

    // "Try again" or a return to Home reads the catalogue again: nothing more is reported.
    becomes(state.copy(catalogue = HomeCatalogue.Loading))
    becomes(state.copy(catalogue = HomeCatalogue.Ready(total = 20, onPhone = 20)))
    assertThat(reports).isEqualTo(1)
  }

  @Test
  fun aCatalogueThatCouldNotBeReadAlsoEndsStartUp() {
    // F-03 States: the error takes the shelf's place; Home is as drawn as it gets.
    showHome()
    becomes(state.copy(catalogue = HomeCatalogue.Failed))
    assertThat(reports).isEqualTo(1)
  }

  @Test
  fun aCatalogueWithoutClipsHasNoShelfToWaitFor() {
    // First run: nothing on the computer or the phone, the teaching block in the shelf's place.
    showHome()
    becomes(state.copy(catalogue = HomeCatalogue.Ready(total = 0, onPhone = 0)))
    assertThat(reports).isEqualTo(1)
  }
}
