package com.mapineda48.phonotrainer.core.ui.component

import android.content.Context
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.InputModeManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.test.core.app.ApplicationProvider
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.designsystem.component.FocusRingShown
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.domain.model.ClipOrigin
import com.mapineda48.phonotrainer.core.domain.model.PauseReason
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * The Library row and the shelf card (design 9.18): what TalkBack hears is the row's words, the row opens the Clip
 * page, the long press and "More actions" open the menu, "Watch" is an accessibility action, and every variant passes
 * the audit.
 */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h2000dp")
class ClipRowTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val compose get() = screen.compose
  private val asked = mutableListOf<String>()

  private fun SemanticsNodeInteraction.description(): String =
    fetchSemanticsNode().config[SemanticsProperties.ContentDescription].joinToString(" ")

  private fun SemanticsNodeInteraction.actionLabels(): List<String> =
    fetchSemanticsNode().config[SemanticsActions.CustomActions].map { it.label }

  /** The app's focus ring is on (shown) or off, as `Modifier.focusRing` says in the semantics (design 11, A-13). */
  private fun ring(shown: Boolean) = SemanticsMatcher.expectValue(FocusRingShown, shown)

  @Test
  fun aRowReadsAsOneSentenceAndOpensTheClipPage() {
    val row = ClipCardSamples.rows.first()
    screen.checkEach(ScreenVariant.REQUIRED, content = {
      ClipRow(row, onWatch = { asked += "watch" }, onOpen = { asked += "open" }, onMore = { asked += "more" })
    }) {
      assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).description())
        .isEqualTo(ClipCardCopy.rowSentence(row.clip, ApplicationProvider.getApplicationContext<Context>().resources))
    }
    compose.onNodeWithTag(ClipCardTags.OPEN).performClick()
    compose.onNodeWithTag(ClipCardTags.OPEN).performTouchInput { longClick() }
    compose.onNodeWithContentDescription("More actions for “Coffee shop small talk”").assertIsDisplayed().performClick()
    assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).actionLabels()).containsExactly("Watch", "More actions").inOrder()
    val watch = compose.onNodeWithTag(ClipCardTags.OPEN).fetchSemanticsNode().config[SemanticsActions.CustomActions].first()
    watch.action()
    assertThat(asked).containsExactly("open", "more", "more", "watch").inOrder()
  }

  @Test
  fun everyAvailabilityAndTagIsShownAndSpoken() {
    var current by mutableStateOf(ClipCardSamples.rows.first())
    val cases = listOf(
      ClipAvailability.OnThisPhone to "On this phone",
      ClipAvailability.Bringing(45) to "Bringing to this phone 45 %",
      ClipAvailability.NotOnThisPhone to "Not on this phone",
      ClipAvailability.GettingReadyOnComputer to "Getting ready on your computer",
      ClipAvailability.DownloadPaused(PauseReason.BUDGET_REACHED) to "Download paused: storage budget reached",
      ClipAvailability.NeedsDownloadingAgain to "Needs downloading again",
    )
    screen.setContent(ScreenVariant.REQUIRED.first()) { Column { ClipRow(current, {}, {}, {}) } }
    cases.forEach { (availability, words) ->
      current = current.copy(clip = current.clip.copy(availability = availability))
      ScreenVariant.REQUIRED.forEach { variant ->
        screen.show(variant)
        assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).description()).contains(words)
        screen.audit()
      }
    }
    current = current.copy(clip = current.clip.copy(olderRules = true, origin = ClipOrigin.FORGOTTEN_COMPUTER))
    compose.waitForIdle()
    assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).description())
      .contains("Older rules: re-analyze on your computer to update, From a computer you forgot")
    current = current.copy(clip = current.clip.copy(origin = ClipOrigin.OTHER_LIBRARY))
    compose.waitForIdle()
    assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).description()).endsWith("From another library")
  }

  @Test
  fun aClipDeletedOnTheComputerOffersNoWatchOnItsRowOrCard() {
    // While another screen holds it (spec F-05 States, 7.9; CR-FOLLOWUP-LIB-1) the feed has already left its shorts out
    // (spec F-06 States), so "Watch" would open it empty; the row and the card still open the Clip page and the menu.
    val row = ClipCardSamples.rows.first().let { it.copy(clip = it.clip.copy(deletedOnComputer = true)) }
    val card = ClipCardSamples.shelf.let { it.copy(clip = it.clip.copy(deletedOnComputer = true)) }
    var current by mutableStateOf(row)
    var shelf by mutableStateOf(false)
    screen.setContent(ScreenVariant.REQUIRED.first()) {
      if (shelf) {
        ClipCard(card, onWatch = { asked += "watch" }, onOpen = { asked += "open" }, onMore = { asked += "more" })
      } else {
        ClipRow(current, onWatch = { asked += "watch" }, onOpen = { asked += "open" }, onMore = { asked += "more" })
      }
    }
    ScreenVariant.REQUIRED.forEach { variant ->
      screen.show(variant)
      assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).actionLabels()).containsExactly("More actions")
      screen.audit()
    }
    compose.onNodeWithTag(ClipCardTags.OPEN).performClick()
    compose.onNodeWithTag(ClipCardTags.OPEN).fetchSemanticsNode().config[SemanticsActions.CustomActions].single().action()

    shelf = true
    compose.waitForIdle()
    assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).actionLabels()).containsExactly("More actions")
    compose.onNodeWithTag(ClipCardTags.OPEN).performClick()

    // The flag is the only difference: without it the same row offers "Watch".
    current = ClipCardSamples.rows.first()
    shelf = false
    compose.waitForIdle()
    assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).actionLabels()).containsExactly("Watch", "More actions").inOrder()
    assertThat(asked).containsExactly("open", "more", "open").inOrder()
  }

  /**
   * Design 11, A-13 (CR-A11Y-2): the open target of [content] (a Library row or a Home shelf card) is a control, so the
   * keyboard, the D-pad and switch access see the app's focus ring on it once it has the focus, and only then.
   */
  @OptIn(ExperimentalComposeUiApi::class)
  private fun assertTheOpenTargetShowsTheFocusRing(content: @Composable () -> Unit) {
    lateinit var input: InputModeManager
    screen.setContent(ScreenVariant.REQUIRED.first()) {
      input = LocalInputModeManager.current
      Column {
        content()
        // Something else to hold the focus first, so the ring is seen to follow it.
        Box(Modifier.size(48.dp).focusable().testTag(ELSEWHERE))
      }
    }
    val open = compose.onNodeWithTag(ClipCardTags.OPEN)
    compose.runOnIdle { input.requestInputMode(InputMode.Keyboard) }
    compose.onNodeWithTag(ELSEWHERE).performSemanticsAction(SemanticsActions.RequestFocus)
    open.assert(ring(false))
    open.performSemanticsAction(SemanticsActions.RequestFocus)
    open.assertIsFocused().assert(ring(true))
    compose.onNodeWithTag(ELSEWHERE).performSemanticsAction(SemanticsActions.RequestFocus)
    open.assert(ring(false))
  }

  @Test
  fun aRowsOpenTargetShowsTheFocusRingWhenTheKeyboardReachesIt() {
    assertTheOpenTargetShowsTheFocusRing { ClipRow(ClipCardSamples.rows.first(), {}, {}, {}) }
  }

  @Test
  fun aShelfCardShowsTheFocusRingWhenTheKeyboardReachesIt() {
    assertTheOpenTargetShowsTheFocusRing { ClipCard(ClipCardSamples.shelf, {}, {}, {}) }
  }

  @Test
  fun aShelfCardReadsAsOneSentenceWithItsFamiliesAndOffersWatch() {
    screen.checkEach(ScreenVariant.REQUIRED, content = {
      ClipCard(ClipCardSamples.shelf, onWatch = { asked += "watch" }, onOpen = { asked += "open" }, onMore = { asked += "more" })
    }) {
      assertThat(compose.onNodeWithTag(ClipCardTags.OPEN).description()).isEqualTo(
        "Coffee shop small talk, 4 min 21 s · 15 shorts, Reduction 21, t/d processes 14, Assimilation 3, " +
          "Word boundary 9, On this phone, Kept",
      )
    }
    compose.onNodeWithTag(ClipCardTags.OPEN).performClick()
    compose.onNodeWithTag(ClipCardTags.OPEN).performSemanticsAction(SemanticsActions.OnLongClick)
    compose.onNodeWithTag(ClipCardTags.OPEN).fetchSemanticsNode().config[SemanticsActions.CustomActions]
      .single { it.label == "Watch" }.action()
    assertThat(asked).containsExactly("open", "more", "watch").inOrder()
  }

  private companion object {
    const val ELSEWHERE = "test.elsewhere"
  }
}
