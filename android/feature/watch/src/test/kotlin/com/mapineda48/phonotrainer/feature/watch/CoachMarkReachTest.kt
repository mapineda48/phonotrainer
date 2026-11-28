package com.mapineda48.phonotrainer.feature.watch

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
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
 * A Watch coach mark (spec F-01 item 4, F-01-AC4; design 9.23) is on screen while the short plays, and its "Got it" is a
 * whole 48 dp target a touch reaches (A-03), at once, whatever the captions show. The captions follow the word being
 * said (design 9.4), so a mark that waited under the phrases, inside the captions' scrolling area, stayed below their
 * fold: the accessibility sweep found "Got it" with empty bounds on the managed device while a short played.
 *
 * The window is the design phone (412 × 915 dp) under the shell's bars, and text is measured for real (native graphics),
 * as on the phone: without it Robolectric measures every word as 0 wide, and the captions look shorter than they are.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h760dp-xxhdpi")
class CoachMarkReachTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val compose get() = screen.compose

  @Test
  fun whileAShortPlaysTheCoachMarkIsOnScreenAndGotItTakesATouch() {
    val calls = mutableListOf<String>()
    val actions = WatchActions(
      card = CardCallbacks(onDismissCoach = { calls += "dismiss:$it" }, onTogglePlay = { calls += "toggle" }, onHold = { calls += "hold:$it" }),
    )
    val state = WatchPreviewData.ready(mode = ModeName.Mix(today = true)).copy(
      coachMark = WatchCoachMark.TAP_WORD,
      playback = IdlePlayback.copy(playing = true, firstFrameRendered = true),
    )
    // The second phrase is being said, on its last word: the captions have followed it. The Watch audit measures the
    // words the captions scroll away by their own size.
    val variants = listOf(ScreenVariant()) + ScreenVariant.REQUIRED
    screen.checkEachScrolling(variants, {
      WatchScreen(state = state, positionMs = { SECOND_PHRASE_LAST_WORD_MS }, volumeMuted = false, actions = actions)
    }) { variant ->
      val gotIt = compose.onNodeWithTag(UiTags.COACH_GOT_IT).assertIsDisplayed().fetchSemanticsNode()
      val density = compose.density.density
      val bounds = gotIt.touchBoundsInRoot
      assertWithMessage("the on-screen height of \"Got it\" in dp").that(bounds.height / density).isAtLeast(MIN_TARGET_DP - 0.5f)
      assertWithMessage("the on-screen width of \"Got it\" in dp").that(bounds.width / density).isAtLeast(MIN_TARGET_DP - 0.5f)
      // The mark never takes the room of the words it explains: the word being said stays in view.
      if (variant.fontScale < LARGE_TEXT) compose.onNodeWithTag(WatchTags.word(SECOND_PHRASE, LAST_WORD)).assertIsDisplayed()
    }
    // A touch on the mark's words stops there, and one on "Got it" dismisses it: neither reaches the picture under the
    // mark, so the short neither pauses nor slows.
    compose.onNodeWithTag(WatchTags.COACH).performTouchInput { click(Offset(centerX, height * WORDS_AT)) }
    // Past the picture's double-tap window, when it would take a single tap as "pause".
    compose.mainClock.advanceTimeBy(TAP_SETTLES_MS)
    compose.onNodeWithTag(UiTags.COACH_GOT_IT).performClick()
    compose.mainClock.advanceTimeBy(TAP_SETTLES_MS)
    assertThat(calls).containsExactly("dismiss:${WatchCoachMark.TAP_WORD}")
  }

  private companion object {
    const val MIN_TARGET_DP = 48f

    /** Where the mark's tip and sentence are, as a share of its height from its top. */
    const val WORDS_AT = 0.3f

    /** Longer than a double-tap's window (300 ms) and shorter than nothing else the test waits for. */
    const val TAP_SETTLES_MS = 1_000L

    /** "I'm gonna jump in.": its segment and "in", said from 48.5 s to 48.9 s (WatchPreviewData). */
    const val SECOND_PHRASE = 5
    const val LAST_WORD = 3
    const val SECOND_PHRASE_LAST_WORD_MS = 48_600L
  }
}
