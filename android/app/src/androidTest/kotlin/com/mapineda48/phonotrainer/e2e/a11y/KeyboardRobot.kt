package com.mapineda48.phonotrainer.e2e.a11y

import android.graphics.Bitmap
import android.os.SystemClock
import android.view.KeyEvent
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.toSize
import androidx.test.platform.app.InstrumentationRegistry
import com.mapineda48.phonotrainer.core.designsystem.component.FocusRingShown
import com.mapineda48.phonotrainer.core.designsystem.theme.Neutrals
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSizes
import kotlin.math.abs

/**
 * Keyboard and D-pad access (spec A-13, design 11; work-plan WP-19): real key events through the instrumentation, as a
 * hardware keyboard or a D-pad sends them, and what they leave in focus. Each stop is read from the merged semantics
 * tree (the focused node, its words, where it is) and from a screenshot (the focus ring drawn around it: 3 dp of the
 * `focus` token, design 11).
 */
class KeyboardRobot(private val compose: ComposeTestRule) {
  private val instrumentation = InstrumentationRegistry.getInstrumentation()

  /** One element the focus reached. [bounds] is where it is drawn, unclipped, in root coordinates, when it was reached. */
  data class Stop(val id: Int, val name: String, val bounds: Rect, val ringShown: Boolean, val ringDrawn: Boolean)

  /** Presses and releases [keyCode] ([shift] held for Shift+Tab), then waits until the app is idle. */
  fun press(keyCode: Int, shift: Boolean = false) {
    if (shift) {
      val meta = KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON
      val now = SystemClock.uptimeMillis()
      instrumentation.sendKeySync(KeyEvent(now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_SHIFT_LEFT, 0, meta))
      instrumentation.sendKeySync(KeyEvent(now, now, KeyEvent.ACTION_DOWN, keyCode, 0, meta))
      instrumentation.sendKeySync(KeyEvent(now, SystemClock.uptimeMillis(), KeyEvent.ACTION_UP, keyCode, 0, meta))
      instrumentation.sendKeySync(KeyEvent(now, SystemClock.uptimeMillis(), KeyEvent.ACTION_UP, KeyEvent.KEYCODE_SHIFT_LEFT, 0, 0))
    } else {
      instrumentation.sendKeyDownUpSync(keyCode)
    }
    compose.waitForIdle()
  }

  /** The node that has the input focus now, or null. */
  fun focused(): SemanticsNode? = compose.onAllNodes(isFocused()).fetchSemanticsNodes(atLeastOneRootRequired = false).firstOrNull()

  /** The node with [id] if it is still composed. */
  fun node(id: Int): SemanticsNode? =
    compose.onAllNodes(SemanticsMatcher("node $id") { it.id == id }).fetchSemanticsNodes(atLeastOneRootRequired = false).firstOrNull()

  /** The focused node as a [Stop]: its name, where it is, and whether its focus ring is on (semantics) and drawn (pixels). */
  fun stop(node: SemanticsNode): Stop {
    val bounds = unclipped(node)
    return Stop(
      id = node.id,
      name = nameOf(node),
      bounds = bounds,
      ringShown = node.config.getOrNull(FocusRingShown) == true,
      ringDrawn = ringDrawn(bounds),
    )
  }

  /** Where [node] is drawn, unclipped, in root coordinates. */
  fun unclipped(node: SemanticsNode): Rect = Rect(node.positionInRoot, node.size.toSize())

  /** "tag | words" of a node, to name it in a failure and to match it against the page's clickable nodes. */
  fun nameOf(node: SemanticsNode): String {
    val tag = node.config.getOrNull(SemanticsProperties.TestTag)
    val words = node.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
      ?: node.config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
    return listOfNotNull(tag, words?.takeIf { it.isNotBlank() }).joinToString(" | ").ifEmpty { "node ${node.id}" }
  }

  /** Whether [node] sits inside the node tagged [tag] (a destination's root). */
  fun isInside(node: SemanticsNode, tag: String): Boolean {
    var parent: SemanticsNode? = node
    while (parent != null) {
      if (parent.config.getOrNull(SemanticsProperties.TestTag) == tag) return true
      parent = parent.parent
    }
    return false
  }

  /**
   * The clickable, enabled nodes inside the node tagged [tag] that are composed now, by name; a node reported to its
   * owner (`KnownDefects.skip`) is left out.
   */
  fun clickableInside(tag: String): Set<String> =
    compose.onAllNodes(hasClickAction()).fetchSemanticsNodes(atLeastOneRootRequired = false)
      .filter { isInside(it, tag) && SemanticsProperties.Disabled !in it.config && !KnownDefects.skip(it) }
      .map(::nameOf)
      .toSet()

  /**
   * Whether the clickable control named [name] inside the node tagged [tag] can take the focus (it says so with the
   * Focused property) and where it is, or that it is not composed now: the words of a missed control in a failure.
   */
  fun focusability(name: String, tag: String): String {
    val node = compose.onAllNodes(hasClickAction()).fetchSemanticsNodes(atLeastOneRootRequired = false)
      .firstOrNull { isInside(it, tag) && nameOf(it) == name } ?: return "not composed now"
    val focusable = if (SemanticsProperties.Focused in node.config) "focusable" else "not focusable"
    return "$focusable, at ${unclipped(node)}"
  }

  /**
   * Reading order (A-13): [next] comes after [previous] when it starts below it, or, on the same line (their heights
   * overlap), not to its left. Both are measured in the same frame, after the move, so a scroll moves them together.
   */
  fun readsAfter(previous: Rect, next: Rect, tolerancePx: Float): Boolean = when {
    next.top >= previous.bottom - tolerancePx -> true
    next.bottom > previous.top + tolerancePx -> next.left >= previous.left - tolerancePx
    else -> false
  }

  /**
   * Whether the focus ring is drawn around [bounds] on screen now: along the element's edges (from [BAND_DP] outside to
   * [BAND_DP] inside, where the ring's 3 dp sit 2 dp outside the element, design 11), at least [COVERAGE] of the
   * positions show the `focus` colour of the light or the dark theme. An edge a scroll container cuts lowers the
   * coverage but not below it.
   */
  fun ringDrawn(bounds: Rect): Boolean {
    val image: Bitmap = compose.onRoot().captureToImage().asAndroidBitmap()
    val density = instrumentation.targetContext.resources.displayMetrics.density
    val band = (BAND_DP * density).toInt().coerceAtLeast(2)
    val left = bounds.left.toInt()
    val top = bounds.top.toInt()
    val right = bounds.right.toInt()
    val bottom = bounds.bottom.toInt()
    var positions = 0
    var ringed = 0
    fun inImage(x: Int, y: Int) = x in 0 until image.width && y in 0 until image.height
    fun anyFocus(points: Sequence<Pair<Int, Int>>) = points.any { (x, y) -> inImage(x, y) && isFocusColour(image.getPixel(x, y)) }
    for (x in left until right) {
      positions += 2
      if (anyFocus((top - band..top + band).asSequence().map { x to it })) ringed++
      if (anyFocus((bottom - band..bottom + band).asSequence().map { x to it })) ringed++
    }
    for (y in top until bottom) {
      positions += 2
      if (anyFocus((left - band..left + band).asSequence().map { it to y })) ringed++
      if (anyFocus((right - band..right + band).asSequence().map { it to y })) ringed++
    }
    image.recycle()
    return positions > 0 && ringed >= positions * COVERAGE
  }

  private fun isFocusColour(pixel: Int): Boolean = FOCUS.any { focus ->
    abs(android.graphics.Color.red(pixel) - android.graphics.Color.red(focus)) <= TOLERANCE &&
      abs(android.graphics.Color.green(pixel) - android.graphics.Color.green(focus)) <= TOLERANCE &&
      abs(android.graphics.Color.blue(pixel) - android.graphics.Color.blue(focus)) <= TOLERANCE
  }

  companion object {
    /** The ring is 3 dp wide, 2 dp outside the element (PhonoSizes.focusRing, PhonoSizes.focusOffset): look 5 dp both ways. */
    private val BAND_DP: Float = PhonoSizes.focusRing.value + PhonoSizes.focusOffset.value

    /** Share of the edge positions that must show the ring (rounded corners and a cut edge take some). */
    private const val COVERAGE = 0.4f

    /** Per channel: anti-aliasing at the ring's edge. */
    private const val TOLERANCE = 24

    private val FOCUS = listOf(Neutrals.Light.focus.toArgb(), Neutrals.Dark.focus.toArgb())
  }
}
