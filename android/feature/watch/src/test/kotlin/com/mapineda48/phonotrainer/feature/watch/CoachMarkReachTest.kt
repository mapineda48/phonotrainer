package com.mapineda48.phonotrainer.feature.watch

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithTag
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
 * fold: the accessibility sweep found "Got it" with empty bounds on the managed device while a short played. The mark
 * floats over the picture instead, where each card type anchors it: on a landscape picture's lower edge, on a portrait
 * picture's caption slip (clear of the rail capsule), and never off the card.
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

  private fun playing(page: FeedPage.Short = WatchPreviewData.shortPage(), mark: WatchCoachMark = WatchCoachMark.TAP_WORD) =
    WatchPreviewData.ready(page, mode = ModeName.Mix(today = true)).copy(
      coachMark = mark,
      playback = IdlePlayback.copy(playing = true, firstFrameRendered = true),
    )

  @Test
  fun whileAShortPlaysTheCoachMarkIsOnScreenAndGotItTakesATouch() {
    val calls = mutableListOf<String>()
    val actions = WatchActions(
      card = CardCallbacks(onDismissCoach = { calls += "dismiss:$it" }, onTogglePlay = { calls += "toggle" }, onHold = { calls += "hold:$it" }),
    )
    val state = playing()
    // The second phrase is being said, on its last word: the captions have followed it. The Watch audit measures the
    // words the captions scroll away by their own size.
    val variants = listOf(ScreenVariant()) + ScreenVariant.REQUIRED
    screen.checkEachScrolling(variants, {
      WatchScreen(state = state, positionMs = { SECOND_PHRASE_LAST_WORD_MS }, volumeMuted = false, actions = actions)
    }) { variant ->
      assertGotItIsAWholeTarget()
      // Its foot on the picture's lower edge, pointing down at the words.
      val mark = bounds(WatchTags.COACH)
      val picture = bounds(WatchTags.MEDIA)
      if (variant.fontScale < LARGE_TEXT) {
        assertWithMessage("the mark's foot, in dp above the picture's lower edge").that(dp(picture.bottom - mark.bottom))
          .isWithin(1f).of(GUTTER_DP)
        // The mark never takes the room of the words it explains: the word being said stays in view, uncovered.
        compose.onNodeWithTag(WatchTags.word(SECOND_PHRASE, LAST_WORD)).assertIsDisplayed()
        assertWithMessage("the mark over the word being said").that(mark.overlaps(bounds(WatchTags.word(SECOND_PHRASE, LAST_WORD))))
          .isFalse()
      }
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

  @Test
  fun onAPortraitShortTheMarkStandsOnTheCaptionSlipClearOfTheRail() {
    val state = playing(WatchPreviewData.shortPage(width = 720, height = 1280))
    val variants = listOf(ScreenVariant(), ScreenVariant(fontScale = LARGE_TEXT)) + ScreenVariant.REQUIRED
    screen.checkEachScrolling(variants, {
      WatchScreen(state = state, positionMs = { SECOND_PHRASE_LAST_WORD_MS }, volumeMuted = false, actions = WatchActions())
    }) { variant ->
      assertGotItIsAWholeTarget()
      val mark = bounds(WatchTags.COACH)
      // The rail capsule floats beside the slip (the action bar under the picture at large text): the mark covers none
      // of its buttons, so none is out of reach while it shows.
      ACTIONS.forEach { tag ->
        compose.onAllNodesWithTag(tag).fetchSemanticsNodes().map { it.boundsInRoot }.filterNot { it.isEmpty }.forEach {
          assertWithMessage("the mark over $tag").that(mark.overlaps(it)).isFalse()
        }
      }
      // It points down at the slip's words: as wide as the slip, its foot on the slip's top edge (or on the slip,
      // when the room above the slip is shorter than the mark).
      val slip = bounds(WatchTags.CAPTION_SLIP)
      assertWithMessage("the mark's start, in dp").that(dp(mark.left)).isWithin(1f).of(dp(slip.left))
      assertWithMessage("the mark's end, in dp").that(dp(mark.right)).isWithin(1f).of(dp(slip.right))
      val foot = dp(mark.bottom - slip.top)
      assertWithMessage("the mark's foot, in dp below the slip's top edge").that(foot).isAtLeast(-SLIP_GAP_DP - 1f)
      assertWithMessage("the mark's foot, in dp below the slip's top edge").that(foot).isAtMost(dp(slip.height))
      if (variant.fontScale < LARGE_TEXT) {
        compose.onNodeWithTag(WatchTags.word(SECOND_PHRASE, LAST_WORD)).assertIsDisplayed()
        assertWithMessage("the mark over the word being said").that(mark.overlaps(bounds(WatchTags.word(SECOND_PHRASE, LAST_WORD))))
          .isFalse()
      }
    }
  }

  @Test
  fun besideTheMarkThePictureStillTakesAPressAndHold() {
    val calls = mutableListOf<String>()
    val actions = WatchActions(
      card = CardCallbacks(onDismissCoach = { calls += "dismiss:$it" }, onTogglePlay = { calls += "toggle" }, onHold = { calls += "hold:$it" }),
    )
    val state = playing(mark = WatchCoachMark.HOLD_SLOW)
    screen.setContent {
      WatchScreen(state = state, positionMs = { SECOND_PHRASE_LAST_WORD_MS }, volumeMuted = false, actions = actions)
    }
    val picture = bounds(WatchTags.MEDIA)
    val mark = bounds(WatchTags.COACH)
    // The gutter beside the mark, level with its middle, is the picture's: holding it slows the short down, as the mark
    // teaches.
    val beside = Offset(mark.left / 2f, mark.center.y - picture.top)
    compose.onNodeWithTag(WatchTags.MEDIA).performTouchInput { longClick(beside, durationMillis = HOLD_MS) }
    compose.mainClock.advanceTimeBy(TAP_SETTLES_MS)
    // The same hold on the mark's words is the mark's: the short does not slow down.
    compose.onNodeWithTag(WatchTags.COACH).performTouchInput { longClick(Offset(centerX, height * WORDS_AT), durationMillis = HOLD_MS) }
    compose.mainClock.advanceTimeBy(TAP_SETTLES_MS)
    assertThat(calls).containsExactly("hold:true", "hold:false").inOrder()
  }

  @Test
  @Config(qualifiers = "w830dp-h400dp-xxhdpi")
  fun onAPhoneOnItsSideTheMarkStaysOnTheCard() {
    // The card is wider than tall: a 16:9 picture as wide as the card is taller than the card, so a foot on its lower
    // edge would leave the mark under the card. The slip, captions and rail have no room there (an open issue), so the
    // audit is not run.
    screen.setContent {
      WatchScreen(state = playing(), positionMs = { SECOND_PHRASE_LAST_WORD_MS }, volumeMuted = false, actions = WatchActions())
    }
    listOf(ScreenVariant(), ScreenVariant(fontScale = 2f)).forEach { variant ->
      screen.show(variant)
      try {
        assertGotItIsAWholeTarget()
      } catch (failure: Throwable) {
        throw AssertionError("At $variant: ${failure.message}", failure)
      }
    }
  }

  /** "Got it" is on screen, its laid-out bounds, clipped, a whole 48 × 48 dp target (a touch target's grow to 48 dp). */
  private fun assertGotItIsAWholeTarget() {
    compose.onNodeWithTag(UiTags.COACH_GOT_IT).assertIsDisplayed()
    val shown = bounds(UiTags.COACH_GOT_IT)
    assertWithMessage("the on-screen height of \"Got it\" in dp").that(dp(shown.height)).isAtLeast(MIN_TARGET_DP - 0.5f)
    assertWithMessage("the on-screen width of \"Got it\" in dp").that(dp(shown.width)).isAtLeast(MIN_TARGET_DP - 0.5f)
  }

  private fun bounds(tag: String): Rect = compose.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot

  private fun dp(px: Float): Float = px / compose.density.density

  private companion object {
    const val MIN_TARGET_DP = 48f

    /** The mark's margin over a landscape picture (PhonoSpacing.gutter) and above a portrait caption slip (s8). */
    const val GUTTER_DP = 16f
    const val SLIP_GAP_DP = 8f

    /** Where the mark's tip and sentence are, as a share of its height from its top. */
    const val WORDS_AT = 0.3f

    /** Longer than a double-tap's window (300 ms) and shorter than nothing else the test waits for. */
    const val TAP_SETTLES_MS = 1_000L
    const val HOLD_MS = 1_000L

    /** The card's buttons: the rail's, or the large-text action bar's. */
    val ACTIONS = listOf(WatchTags.REPLAY, WatchTags.SPEED, WatchTags.LOOP, WatchTags.SHADOW, WatchTags.SAVE, WatchTags.MORE)

    /** "I'm gonna jump in.": its segment and "in", said from 48.5 s to 48.9 s (WatchPreviewData). */
    const val SECOND_PHRASE = 5
    const val LAST_WORD = 3
    const val SECOND_PHRASE_LAST_WORD_MS = 48_600L
  }
}
