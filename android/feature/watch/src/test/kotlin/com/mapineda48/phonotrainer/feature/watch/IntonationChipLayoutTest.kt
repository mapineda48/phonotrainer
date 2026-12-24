package com.mapineda48.phonotrainer.feature.watch

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import com.mapineda48.phonotrainer.core.ui.UiTags
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The intonation badge that closes a phrase (spec F-07 item 4, design 9.4) keeps every part of it laid out, whatever
 * its words take: "Statement · rises", "usually falls", "uptalk" and the uptalk's "What's this?" (spec F-14), a 48 dp
 * target (A-03). They once sat in one row that did not wrap, so on the design phone "What's this?" got what the badges
 * left, no width at all: drawn nowhere, out of reach of a touch. Text is measured for real (native graphics), as on the
 * phone.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class IntonationChipLayoutTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val compose get() = screen.compose

  @Test
  fun theUptalksWhatsThisIsAWholeTargetInsideTheCaptionsAtEveryFontSize() {
    val explained = mutableListOf<String>()
    // Paused on the second phrase, a statement that rises where it usually falls, judged uptalk (WatchPreviewData).
    val state = WatchPreviewData.ready(mode = ModeName.Mix(today = true))
    val variants = listOf(ScreenVariant(), ScreenVariant(fontScale = LARGE_TEXT)) + ScreenVariant.REQUIRED
    screen.checkEachScrolling(variants, {
      // The screen opens "What's this?" on the glossary's entry for the key the control asks for.
      WatchScreen(
        state = state,
        positionMs = { SECOND_PHRASE_MS },
        volumeMuted = false,
        actions = WatchActions(),
        glossary = { key -> explained += key; null },
      )
    }) {
      val density = compose.density.density
      val button = compose.onNodeWithTag(UiTags.EXPLAIN_BUTTON).fetchSemanticsNode()
      assertWithMessage("the width of \"What's this?\" in dp").that(button.size.width / density).isAtLeast(MIN_TARGET_DP - 0.5f)
      assertWithMessage("the height of \"What's this?\" in dp").that(button.size.height / density).isAtLeast(MIN_TARGET_DP - 0.5f)
      val captions = compose.onNodeWithTag(WatchTags.CAPTIONS).fetchSemanticsNode()
      val end = button.positionInRoot.x + button.size.width
      assertWithMessage("\"What's this?\" ends inside the captions (its end $end px, theirs ${captions.boundsInRoot.right} px)")
        .that(end).isAtMost(captions.boundsInRoot.right + 1f)
    }
    // By its click action: at large text the captions hold less than the phrase, and a scroll would move the pager too.
    compose.onNodeWithTag(UiTags.EXPLAIN_BUTTON).performSemanticsAction(SemanticsActions.OnClick)
    compose.waitForIdle()
    assertThat(explained).containsExactly(UPTALK_KEY)
  }

  private companion object {
    const val MIN_TARGET_DP = 48f

    /** In "I'm gonna jump in." (47.2 s to 55.6 s), the second phrase of WatchPreviewData's short. */
    const val SECOND_PHRASE_MS = 48_000L
  }
}
