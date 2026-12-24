package com.mapineda48.phonotrainer.feature.home

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.onNodeWithTag
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * CR-A11Y-3: every chip of "Watch by change" (F-03 item 8, design 9.16 block 8) is laid out with a size, inside its
 * card, at font scale 2.0 in light and dark, on the first run (every chip "Not in your clips yet") and with clips. The
 * card once ended before its last groups, whose chips were laid out at 0 × 0 dp: in the semantics tree, drawn nowhere,
 * out of reach of touch, TalkBack and the keyboard. Text is measured for real (native graphics), as on the phone.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
// A phone's width and a tall window: the whole page is composed and on screen.
@Config(qualifiers = "w412dp-h8000dp")
class HomeChangesLayoutTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val compose get() = screen.compose

  @Test
  fun everyChipOfWatchByChangeIsLaidOutInsideItsCardAtDoubleFontSize() {
    val states = listOf("first run" to HomeSamples.firstRun, "with clips" to HomeSamples.populated)
    var shown by mutableStateOf(states.first().second)
    screen.setContent(ScreenVariant.REQUIRED.first()) { HomeScreen(shown, HomeActions()) }
    states.forEach { (name, state) ->
      shown = state
      ScreenVariant.REQUIRED.forEach { variant ->
        screen.show(variant)
        try {
          val block = compose.onNodeWithTag(HomeTags.block(HomeBlock.CHANGES)).fetchSemanticsNode().boundsInRoot
          state.changes.flatMap { it.chips }.forEach { chip ->
            val node = compose.onNodeWithTag(HomeTags.chip(chip.label)).fetchSemanticsNode()
            val size = "${node.size.width} × ${node.size.height} px"
            assertWithMessage("\"${chip.name}\" has a size ($size)")
              .that(node.size.width > 0 && node.size.height > 0).isTrue()
            val bounds = node.boundsInRoot
            assertWithMessage("\"${chip.name}\" ends inside Watch by change (its bottom ${bounds.bottom}, the block's ${block.bottom})")
              .that(bounds.top >= block.top && bounds.bottom <= block.bottom + 1f).isTrue()
          }
          screen.audit()
        } catch (failure: Throwable) {
          throw AssertionError("$name at $variant: ${failure.message}", failure)
        }
      }
    }
  }
}
