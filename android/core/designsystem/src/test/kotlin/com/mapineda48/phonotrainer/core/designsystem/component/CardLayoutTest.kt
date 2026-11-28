package com.mapineda48.phonotrainer.core.designsystem.component

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.onNodeWithTag
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSpacing
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * A card is as tall as what it holds (design 9.1, A-06): content that wraps, such as a `FlowRow` of chips (Home's
 * "Watch by change", CR-A11Y-3), is laid out whole in every variant at font scale 2.0, so no chip is left at 0 × 0 dp,
 * drawn nowhere and out of reach of touch, TalkBack and the keyboard.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
// A phone's width and a tall window: every card is composed and on screen.
@Config(qualifiers = "w412dp-h8000dp")
class CardLayoutTest {
  @get:Rule
  val screen = PhonoScreenRule()

  @OptIn(ExperimentalLayoutApi::class)
  @Test
  fun everyChipOfAWrappingCardIsLaidOutInsideItAtDoubleFontSize() {
    screen.checkEach(
      variants = ScreenVariant.REQUIRED,
      content = {
        Column(verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s16)) {
          CardVariant.entries.forEach { variant ->
            PaperCard(Modifier.testTag(cardTag(variant)), variant = variant) {
              GROUPS.forEachIndexed { index, chips ->
                Column(verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s8)) {
                  PhonoText("Group ${index + 1}", style = MaterialTheme.typography.titleSmall)
                  FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(PhonoSpacing.chipGap),
                    verticalArrangement = Arrangement.spacedBy(PhonoSpacing.chipGap),
                  ) {
                    chips.forEach { chip -> PhonoChip(chip, Modifier.testTag(chipTag(variant, chip)), onClick = {}) }
                  }
                }
              }
            }
          }
        }
      },
    ) {
      val compose = screen.compose
      CardVariant.entries.forEach { variant ->
        val card = compose.onNodeWithTag(cardTag(variant)).fetchSemanticsNode().boundsInRoot
        val chips = compose.onAllNodes(hasTagStartingWith(chipTag(variant, ""))).fetchSemanticsNodes()
        assertWithMessage("chips of the $variant card").that(chips.size).isEqualTo(GROUPS.sumOf { it.size })
        chips.forEach { chip ->
          val name = "${chip.config[SemanticsProperties.TestTag]} (${chip.size.width} × ${chip.size.height} px)"
          assertWithMessage("$name has a size").that(chip.size.width > 0 && chip.size.height > 0).isTrue()
          val bounds = chip.boundsInRoot
          assertWithMessage("$name ends inside its card (card bottom ${card.bottom}, chip bottom ${bounds.bottom})")
            .that(bounds.top >= card.top && bounds.bottom <= card.bottom + 1f).isTrue()
        }
      }
    }
  }

  private fun cardTag(variant: CardVariant) = "card.${variant.name.lowercase()}"

  private fun chipTag(variant: CardVariant, chip: String) = "chip.${variant.name.lowercase()}.$chip"

  private fun hasTagStartingWith(prefix: String) = SemanticsMatcher("test tag starting with \"$prefix\"") { node ->
    node.config.getOrNull(SemanticsProperties.TestTag)?.startsWith(prefix) == true
  }

  private companion object {
    /** Groups of multi-word chips like Home's: a chip is wider than its longest word, its minimum intrinsic width. */
    val GROUPS = listOf(
      listOf("Vowel reduction · 41", "Monophthongization · 3", "Elided syllable · 0", "Function-word elision · 12"),
      listOf("Flapping · 34", "T/d deletion · 18", "Unreleased t/d · 7", "Glottalization · 0"),
      listOf("Th-stopping · 0", "Palatalization · 5", "Place assimilation · 4"),
      listOf("Linking · 27", "H-dropping · 9"),
      listOf("Lexical contraction · 6"),
      listOf("Elided word · 0"),
    )
  }
}
