package com.mapineda48.phonotrainer.e2e.a11y

import android.content.Context
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.test.platform.app.InstrumentationRegistry
import com.mapineda48.phonotrainer.core.domain.model.ChangeLabel
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.ShortId
import com.mapineda48.phonotrainer.core.navigation.ClipTab
import com.mapineda48.phonotrainer.core.ui.component.ClipCardTags
import com.mapineda48.phonotrainer.feature.home.HomeTags
import com.mapineda48.phonotrainer.feature.library.LibraryTags

/**
 * What the sweep and the keyboard walk leave out, each for a defect reported to its owner with a failing test
 * (work-plan 2.2, 2.6). Remove an entry when its owner's fix is merged: the tests then check it again, and the entry's
 * test is the one that fails without the fix. Each entry names its controls by the owner's tag builders, so a renamed
 * tag cannot silently widen or narrow what is left out.
 */
object KnownDefects {
  fun skip(node: SemanticsNode): Boolean = unlabelledSheetHandle(node) || squeezedHomeChip(node)

  /**
   * CR-A11Y-3 (WP-15, with WP-03's `PaperCard`): Home's "Watch by change" card ends before its last groups, whose
   * chips are laid out at 0 × 0 dp (on the first run "Linking", "H-dropping", "Lexical contraction" and "Elided word";
   * with clips "Elided word"): in the semantics tree, drawn nowhere, and out of reach of touch, TalkBack and the
   * keyboard. `PaperCard` fixes its height at its content's minimum intrinsic height, which a `FlowRow` underestimates,
   * and the `FlowRow` places none of the lines that no longer fit. Failing without the entry: `UnpairedSweepTest.home`,
   * `SeededSweepTest.homeWithClips`, `SeededSweepTest.theConnectAgainBanner` and
   * `KeyboardTraversalTest.homeIsWalkedInReadingOrderWithTheFocusRingOnEachControl`.
   */
  private fun squeezedHomeChip(node: SemanticsNode): Boolean =
    node.config.getOrNull(SemanticsProperties.TestTag)?.startsWith(HOME_CHIP) == true &&
      (node.size.width == 0 || node.size.height == 0)

  /** "home.home.chip.": every chip of "Watch by change". */
  private val HOME_CHIP = HomeTags.chip(ChangeLabel(""))

  /**
   * CR-A11Y-1 (WP-03, `:core:ui` `PhonoSheet`): Material 3 makes a bottom sheet's drag handle a control (a click and
   * "Dismiss"), and `PhonoSheet` fills it with `SheetHandle`, which says nothing, so every `PhonoSheet` opens with an
   * unlabelled button (32 × 24 dp drawn). Failing without the entry: `UnpairedSweepTest.settings` (the Mix sheet) and
   * every sweep test that opens a sheet.
   */
  private fun unlabelledSheetHandle(node: SemanticsNode): Boolean =
    SemanticsActions.Dismiss in node.config && SemanticsActions.OnClick in node.config && !MaterialChrome.labelled(node)

  /**
   * CR-A11Y-2 (WP-16): controls drawn without the app's focus ring (`Modifier.focusRing`, design 11, A-13), so the
   * keyboard and the D-pad reach them with nothing on screen to say so: `ClipCard`'s open target (`ui.clip.open`, the
   * Home shelf and the Library), the Clip page's tabs, its Shorts rows and its Summary's change rows. The keyboard walk
   * still checks their order and that Tab reaches them. Failing without the entry:
   * `KeyboardTraversalTest.homeIsWalkedInReadingOrderWithTheFocusRingOnEachControl` and
   * `theClipPageIsWalkedInReadingOrderWithTheFocusRingOnEachControl`.
   */
  fun drawsNoFocusRing(tag: String?): Boolean =
    tag != null &&
      (tag == ClipCardTags.OPEN || tag in CLIP_TABS || tag.startsWith(SHORT_ROW) || tag.startsWith(CHANGE_ROW))

  private val CLIP_TABS = ClipTab.entries.map(LibraryTags::tab).toSet()

  /** "library.clip.short.": a Shorts row, whatever its first phrase. */
  private val SHORT_ROW = tagPrefix(LibraryTags.short(ShortId(JobId("any"), 0)))

  /** "library.clip.change.": a change row of the Summary. */
  private val CHANGE_ROW = LibraryTags.change(ChangeLabel(""))
}

/**
 * Material 3's own controls, which carry no role and whose semantics an app cannot change: a modal bottom sheet's
 * scrim ("Close sheet", compose-ui's string) and drag handle (the node with the sheet's "Dismiss" action), and the
 * items of a menu (`DropdownMenuItem`, in the menu's popup; Compose has no menu-item role). The sweep checks their
 * labels and sizes, not their role (A-04 asks for a label on every control).
 */
object MaterialChrome {
  private val app: Context = InstrumentationRegistry.getInstrumentation().targetContext

  /** compose-ui's "Close sheet" (the scrim's label), looked up by name: the library keeps its resources private. */
  private val closeSheet: String? = libraryString("close_sheet")

  fun needsNoRole(node: SemanticsNode): Boolean =
    SemanticsActions.Dismiss in node.config || (closeSheet != null && labelOf(node) == closeSheet) || inPopup(node)

  fun labelled(node: SemanticsNode): Boolean = !labelOf(node).isNullOrBlank()

  /** Whether the window of [root] is modal: a dialog, or a bottom sheet (its scrim or its drag handle is there). */
  fun isModal(root: SemanticsNode): Boolean = anyInside(root) { node ->
    SemanticsProperties.IsDialog in node.config ||
      SemanticsActions.Dismiss in node.config ||
      (closeSheet != null && labelOf(node) == closeSheet)
  }

  /** Whether the window of [root] is a popup (a menu), which shows over whatever window it opened from. */
  fun isPopup(root: SemanticsNode): Boolean =
    SemanticsProperties.IsPopup in root.config || root.children.any { SemanticsProperties.IsPopup in it.config }

  private fun anyInside(node: SemanticsNode, test: (SemanticsNode) -> Boolean): Boolean =
    test(node) || node.children.any { anyInside(it, test) }

  private fun inPopup(node: SemanticsNode): Boolean {
    var parent = node.parent
    while (parent != null) {
      if (SemanticsProperties.IsPopup in parent.config) return true
      parent = parent.parent
    }
    return false
  }

  private fun labelOf(node: SemanticsNode): String? =
    node.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
      ?: node.config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }

  @Suppress("DiscouragedApi")
  private fun libraryString(name: String): String? =
    app.resources.getIdentifier(name, "string", app.packageName).takeIf { it != 0 }?.let(app::getString)
}
