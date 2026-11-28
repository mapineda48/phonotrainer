package com.mapineda48.phonotrainer.core.ui

import android.content.Context
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.test.core.app.ApplicationProvider
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoText
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * CR-A11Y-1: Material 3 makes a modal bottom sheet's drag handle a control (a click that expands or dismisses the
 * sheet, and TalkBack's "Dismiss"), so `PhonoSheet`'s handle is labelled and 48 × 48 dp like every control (A-03,
 * A-04, SC-12); the design system's `SheetHandle` alone is a wordless 32 × 24 dp bar.
 */
@RunWith(RobolectricTestRunner::class)
class PhonoSheetA11yTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val app: Context = ApplicationProvider.getApplicationContext()

  @Test
  fun theSheetsDragHandleIsALabelledFullSizeControl() {
    screen.checkEach(
      variants = ScreenVariant.REQUIRED,
      content = { PhonoSheet(onDismiss = {}, title = "Clips in the Mix") { PhonoText("Body") } },
    ) {
      val handle = screen.compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss))
        .fetchSemanticsNodes().single()
      assertWithMessage("the handle's label")
        .that(handle.config.getOrNull(SemanticsProperties.ContentDescription))
        .containsExactly(app.getString(R.string.ui_sheet_handle))
      val density = screen.compose.density.density
      // A small tolerance for sub-pixel rounding of the 48 dp minimum.
      assertWithMessage("the handle's width in dp").that(handle.size.width / density).isAtLeast(MIN_TARGET_DP - 0.5f)
      assertWithMessage("the handle's height in dp").that(handle.size.height / density).isAtLeast(MIN_TARGET_DP - 0.5f)
    }
  }

  private companion object {
    const val MIN_TARGET_DP = 48f
  }
}
