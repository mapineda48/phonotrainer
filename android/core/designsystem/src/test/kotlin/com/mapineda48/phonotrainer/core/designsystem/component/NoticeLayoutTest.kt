package com.mapineda48.phonotrainer.core.designsystem.component

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onNodeWithTag
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoRadius
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSpacing
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoTheme
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import kotlin.math.roundToInt
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * A notice is as tall as what it holds (design 9.1, A-06), as a card is (CR-A11Y-3): an action that wraps, such as a
 * `FlowRow` of chips, is laid out whole for every kind at font scale 2.0, so no chip is left at 0 × 0 dp, drawn nowhere
 * and out of reach of touch, TalkBack and the keyboard; and a caution's ink bar still runs down its whole height.
 */
@RunWith(RobolectricTestRunner::class)
// Without native graphics Robolectric measures text as zero wide, and every chip would fit on one line.
@GraphicsMode(GraphicsMode.Mode.NATIVE)
// A phone's width and a tall window: every notice is composed and on screen.
@Config(qualifiers = "w412dp-h8000dp")
class NoticeLayoutTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private var ink = Color.Unspecified

  @OptIn(ExperimentalLayoutApi::class)
  @Test
  fun everyChipOfAWrappingActionIsLaidOutInsideItsNoticeAtDoubleFontSize() {
    screen.checkEach(
      variants = ScreenVariant.REQUIRED,
      content = {
        ink = PhonoTheme.colors.ink
        Column(verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s16)) {
          NoticeKind.entries.forEach { kind ->
            Notice(
              body = "Nothing of this clip is on this phone.",
              modifier = Modifier.testTag(noticeTag(kind)),
              kind = kind,
              lead = "Offline.",
              action = {
                FlowRow(
                  horizontalArrangement = Arrangement.spacedBy(PhonoSpacing.chipGap),
                  verticalArrangement = Arrangement.spacedBy(PhonoSpacing.chipGap),
                ) {
                  CHIPS.forEach { chip -> PhonoChip(chip, Modifier.testTag(chipTag(kind, chip)), onClick = {}) }
                }
              },
            )
          }
        }
      },
    ) {
      val compose = screen.compose
      NoticeKind.entries.forEach { kind ->
        val notice = compose.onNodeWithTag(noticeTag(kind)).fetchSemanticsNode().boundsInRoot
        val chips = compose.onAllNodes(hasTagStartingWith(chipTag(kind, ""))).fetchSemanticsNodes()
        assertWithMessage("chips of the $kind notice").that(chips.size).isEqualTo(CHIPS.size)
        chips.forEach { chip ->
          val name = "${chip.config[SemanticsProperties.TestTag]} (${chip.size.width} × ${chip.size.height} px)"
          assertWithMessage("$name has a size").that(chip.size.width > 0 && chip.size.height > 0).isTrue()
          val bounds = chip.boundsInRoot
          assertWithMessage("$name ends inside its notice (notice bottom ${notice.bottom}, chip bottom ${bounds.bottom})")
            .that(bounds.top >= notice.top && bounds.bottom <= notice.bottom + 1f).isTrue()
        }
      }
      assertTheCautionBarRunsDownTheWholeNotice()
    }
  }

  /** The caution's 3 dp ink bar at its start, sampled from just below its top corner to just above its bottom one. */
  private fun assertTheCautionBarRunsDownTheWholeNotice() {
    val node = screen.compose.onNodeWithTag(noticeTag(NoticeKind.CAUTION))
    val image = node.captureToImage().toPixelMap()
    val density = screen.compose.density.density
    val x = (BAR_SAMPLE_DP * density).roundToInt()
    val corner = (PhonoRadius.medium.value * density).roundToInt()
    val rows = listOf(corner, image.height / 2, image.height - 1 - corner)
    rows.forEach { y ->
      assertWithMessage("the caution bar at ($x, $y) of a ${image.width} × ${image.height} px notice")
        .that(image[x, y]).isEqualTo(ink)
    }
  }

  private fun noticeTag(kind: NoticeKind) = "notice.${kind.name.lowercase()}"

  private fun chipTag(kind: NoticeKind, chip: String) = "chip.${kind.name.lowercase()}.$chip"

  private fun hasTagStartingWith(prefix: String) = SemanticsMatcher("test tag starting with \"$prefix\"") { node ->
    node.config.getOrNull(SemanticsProperties.TestTag)?.startsWith(prefix) == true
  }

  private companion object {
    /** Multi-word chips, as Home's: a chip is wider than its longest word, its minimum intrinsic width. */
    val CHIPS = listOf(
      "Vowel reduction · 41", "Monophthongization · 3", "Function-word elision · 12", "Flapping · 34",
      "T/d deletion · 18", "Palatalization · 5", "Place assimilation · 4", "Lexical contraction · 6", "Elided word · 0",
    )

    /** Inside the 3 dp bar, clear of its anti-aliased edge. */
    const val BAR_SAMPLE_DP = 1f
  }
}
