package com.mapineda48.phonotrainer.feature.library

import android.content.Context
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.test.core.app.ApplicationProvider
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.navigation.ClipTab
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The Clip page's tab row (design 10.2 P-02) keeps the geometry it had before its tabs drew the focus ring
 * (CR-A11Y-2): 49 dp at font scale 1.0, the words 12 dp below its top, a 3 dp bar at its bottom on the hairline,
 * and each tab a target of at least 48 dp at every font scale (A-03). The ring is drawn 2 dp around the tab and takes
 * no room of its own.
 */
@RunWith(RobolectricTestRunner::class)
// Text has its real size only with native graphics.
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h5000dp")
class ClipTabsLayoutTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val compose get() = screen.compose
  private val app: Context = ApplicationProvider.getApplicationContext()

  @Test
  fun theTabRowKeepsItsHeightAndItsWordsTheirPlace() {
    screen.checkEach(
      variants = listOf(ScreenVariant()) + ScreenVariant.REQUIRED,
      content = { ClipScreen(LibrarySamples.page, ClipActions()) },
    ) { variant ->
      val density = compose.density.density
      val row = compose.onNodeWithTag(LibraryTags.CLIP_TABS, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
      val tabs = listOf(ClipTab.SHORTS, ClipTab.SUMMARY)
      val targets = tabs.map { compose.onNodeWithTag(LibraryTags.tab(it)).fetchSemanticsNode().boundsInRoot }
      val words = compose.onNode(
        hasText(app.getString(R.string.clip_page_tab_shorts)) and hasAnyAncestor(hasTestTag(LibraryTags.tab(ClipTab.SHORTS))),
        useUnmergedTree = true,
      ).fetchSemanticsNode().boundsInRoot
      if (variant.fontScale == 1f) {
        // Before the ring (and 55 dp with a ring that took its room): 22 dp of words, 12 dp above and below, the bar.
        assertWithMessage("the tab row's height in dp").that(row.height / density).isWithin(TOLERANCE_DP).of(ROW_DP)
      }
      assertWithMessage("the words' place below the row's top in dp")
        .that((words.top - row.top) / density).isWithin(TOLERANCE_DP).of(WORDS_TOP_DP)
      targets.forEachIndexed { index, target ->
        val name = "the ${tabs[index]} tab"
        assertWithMessage("$name's height in dp").that(target.height / density).isAtLeast(MIN_TARGET_DP - TOLERANCE_DP)
        // The ring takes no room: each tab is the row's whole height, its bar on the hairline under the row.
        assertWithMessage("$name's top, from the row's").that((target.top - row.top) / density).isWithin(TOLERANCE_DP).of(0f)
        assertWithMessage("$name's height, against the row's").that(target.height).isWithin(TOLERANCE_DP * density).of(row.height)
      }
    }
  }

  private companion object {
    const val MIN_TARGET_DP = 48f
    const val ROW_DP = 49f
    const val WORDS_TOP_DP = 12f

    /** Sub-pixel rounding. */
    const val TOLERANCE_DP = 0.5f
  }
}
