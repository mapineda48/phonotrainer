package com.mapineda48.phonotrainer.e2e.a11y

import android.content.Context
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.test.platform.app.InstrumentationRegistry

/**
 * What the sweep and the keyboard walk leave out, each for a defect reported to its owner with a failing test
 * (work-plan 2.2, 2.6). Add an entry, named by the owner's tag builders, only with its change request, and remove it
 * when the owner's fix is merged: the tests then check it again. Empty since round 2's fixes merged (CR-A11Y-1: the
 * sheet's drag handle; CR-A11Y-2: the focus ring of the clip card, the Clip page's tabs and rows; CR-A11Y-3: Home's
 * change chips).
 */
object KnownDefects {
  @Suppress("UNUSED_PARAMETER")
  fun skip(node: SemanticsNode): Boolean = false
}

/**
 * Material 3's own controls, which carry no role and whose semantics an app cannot change: a modal bottom sheet's scrim
 * ("Close sheet", compose-ui's string), the node with a sheet's "Dismiss" action (`PhonoSheet`'s own drag handle is a
 * button since round 3, so the exemption no longer matters for it), and the items of a menu (`DropdownMenuItem`, in the
 * menu's popup; Compose has no menu-item role). The sweep checks their labels and sizes, not their role (A-04 asks for
 * a label on every control).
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
