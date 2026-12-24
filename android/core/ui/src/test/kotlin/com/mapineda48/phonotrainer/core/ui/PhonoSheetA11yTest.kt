package com.mapineda48.phonotrainer.core.ui

import android.content.Context
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.InputModeManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.core.app.ApplicationProvider
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.designsystem.component.FocusRingShown
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoText
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * A sheet's drag handle (design 9.9) is a control: a click that expands or dismisses the sheet, and TalkBack's
 * "Dismiss", "Expand" and "Collapse" (Material 3's). So `PhonoSheet`'s handle is labelled and 48 × 48 dp like every
 * control (A-03, A-04, SC-12; CR-A11Y-1), carries a test tag, and draws the app's one focus ring when the keyboard, the
 * D-pad or switch access reaches it (design 11, A-13); the design system's `SheetHandle` alone is a wordless
 * 32 × 24 dp bar.
 */
@RunWith(RobolectricTestRunner::class)
class PhonoSheetA11yTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val compose get() = screen.compose
  private val app: Context = ApplicationProvider.getApplicationContext()
  private val handle get() = compose.onNodeWithTag(UiTags.SHEET_HANDLE)

  @Test
  fun theSheetsDragHandleIsALabelledFullSizeControl() {
    screen.checkEach(
      variants = ScreenVariant.REQUIRED,
      content = { PhonoSheet(onDismiss = {}, title = "Clips in the Mix") { PhonoText("Body") } },
    ) {
      val node = handle.fetchSemanticsNode()
      assertWithMessage("the handle is the sheet's one Dismiss")
        .that(compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss)).fetchSemanticsNodes().map { it.id })
        .containsExactly(node.id)
      assertWithMessage("the handle's label")
        .that(node.config.getOrNull(SemanticsProperties.ContentDescription))
        .containsExactly(app.getString(R.string.ui_sheet_handle))
      val density = compose.density.density
      // A small tolerance for sub-pixel rounding of the 48 dp minimum.
      assertWithMessage("the handle's width in dp").that(node.size.width / density).isAtLeast(MIN_TARGET_DP - 0.5f)
      assertWithMessage("the handle's height in dp").that(node.size.height / density).isAtLeast(MIN_TARGET_DP - 0.5f)
    }
  }

  @OptIn(ExperimentalComposeUiApi::class)
  @Test
  fun theSheetsDragHandleShowsTheFocusRingWhenTheKeyboardReachesIt() {
    lateinit var input: InputModeManager
    screen.setContent(ScreenVariant.REQUIRED.first()) {
      PhonoSheet(onDismiss = {}, title = "Clips in the Mix") {
        // The sheet is a window of its own, with its own input mode.
        input = LocalInputModeManager.current
        PhonoButton(text = "Done", onClick = {}, modifier = Modifier.testTag(DONE))
      }
    }
    // In keyboard mode a sheet that opens may put the focus on its first control, the handle: start elsewhere.
    compose.runOnIdle { input.requestInputMode(InputMode.Keyboard) }
    compose.onNodeWithTag(DONE).performSemanticsAction(SemanticsActions.RequestFocus)
    compose.onNodeWithTag(DONE).assertIsFocused()
    handle.assert(ring(false))

    handle.performSemanticsAction(SemanticsActions.RequestFocus)
    handle.assertIsFocused().assert(ring(true))

    compose.onNodeWithTag(DONE).performSemanticsAction(SemanticsActions.RequestFocus)
    handle.assert(ring(false))
  }

  @Test
  fun theSheetsDragHandleExpandsCollapsesAndDismissesTheSheet() {
    var dismissed = 0
    screen.setContent { PhonoSheet(onDismiss = { dismissed++ }, title = "Words we use") { TallContent() } }
    // A sheet taller than half the window opens half way; the handle offers "Expand", as Material's does.
    handle.assert(SemanticsMatcher.keyIsDefined(SemanticsActions.Expand))
    handle.performSemanticsAction(SemanticsActions.Expand)
    handle.assert(SemanticsMatcher.keyIsDefined(SemanticsActions.Collapse))
      .assert(SemanticsMatcher.keyNotDefined(SemanticsActions.Expand))
    handle.performSemanticsAction(SemanticsActions.Collapse)
    handle.assert(SemanticsMatcher.keyIsDefined(SemanticsActions.Expand))
    // A tap on the handle of a half-open sheet opens it whole, and on an open one dismisses it.
    handle.performClick()
    handle.assert(SemanticsMatcher.keyIsDefined(SemanticsActions.Collapse))
    assertThat(dismissed).isEqualTo(0)
    handle.performClick()
    compose.waitForIdle()
    assertThat(dismissed).isEqualTo(1)
  }

  @Test
  fun theSheetsDragHandleDismissesTheSheetForTalkBack() {
    var dismissed = 0
    screen.setContent { PhonoSheet(onDismiss = { dismissed++ }, title = "Clips in the Mix") { PhonoText("Body") } }
    handle.performSemanticsAction(SemanticsActions.Dismiss)
    compose.waitForIdle()
    assertThat(dismissed).isEqualTo(1)
  }

  @Composable
  private fun TallContent() {
    Column {
      repeat(TALL_LINES) { PhonoText("Line ${it + 1} of a sheet taller than half the window") }
    }
  }

  /** The app's focus ring is on (shown) or off, as `Modifier.focusRing` says in the semantics (design 11, A-13). */
  private fun ring(shown: Boolean) = SemanticsMatcher.expectValue(FocusRingShown, shown)

  private companion object {
    const val MIN_TARGET_DP = 48f
    const val DONE = "test.sheet.done"
    const val TALL_LINES = 40
  }
}
