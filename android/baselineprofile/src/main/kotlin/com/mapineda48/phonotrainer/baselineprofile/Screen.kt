package com.mapineda48.phonotrainer.baselineprofile

import android.graphics.Rect
import android.os.SystemClock
import android.os.Trace
import android.widget.EditText
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Condition
import androidx.test.uiautomator.Configurator
import androidx.test.uiautomator.Direction
import androidx.test.uiautomator.Searchable
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.util.concurrent.TimeoutException
import java.util.regex.Pattern

/**
 * The numbers of one of the app's texts, in order ("12 of 20 clips" is 12, 20): what these journeys read of its words,
 * which they never compare as text. Digits spelled out, not `\d` (decisions on ICU, AGENTS.md 6).
 */
internal fun numbers(text: String?): List<Int> =
  text.orEmpty().split(Regex("[^0-9]+")).filter { it.isNotEmpty() }.map { it.toInt() }

/**
 * The app's screen as the black box sees it: nodes found by the test tags the app exposes as resource ids
 * ([AppTags]), never by words. Every wait polls the screen with a timeout (never a fixed delay), and a failure says
 * which tags were on screen, so a run on the managed device says where it stood.
 */
internal class Screen(val device: UiDevice) {
  private val minVisiblePx =
    (MIN_VISIBLE_DP * InstrumentationRegistry.getInstrumentation().context.resources.displayMetrics.density).toInt()

  /** Waits for the node tagged [tag]. */
  fun find(tag: String, timeoutMs: Long = UI_TIMEOUT_MS): UiObject2 =
    device.wait(Until.findObject(By.res(tag)), timeoutMs) ?: fail("$tag did not appear within ${timeoutMs / 1000} s")

  fun has(tag: String): Boolean = device.hasObject(By.res(tag))

  /**
   * Waits for the node tagged [tag] to stand still, the same bounds on two reads in a row, and returns it: with
   * animations on, a node found during a screen's transition or a slip's change of form is tapped where it no longer
   * is, and the tap does nothing.
   */
  fun settled(tag: String, timeoutMs: Long = UI_TIMEOUT_MS): UiObject2 {
    var last: Rect? = null
    return settledOrNull(tag, timeoutMs) { last = it }
      ?: fail("$tag standing still: not seen within ${timeoutMs / 1000} s; last seen: ${last?.toShortString()}")
  }

  /** [settled], or null when [tag] did not stand still on screen within [timeoutMs]; [seen] gets each bounds read. */
  private fun settledOrNull(tag: String, timeoutMs: Long, seen: (Rect?) -> Unit = {}): UiObject2? {
    var last: Rect? = null
    var node: UiObject2? = null
    val still = holds(timeoutMs) {
      val now = device.findObject(By.res(tag))
      val bounds = now?.visibleBounds?.takeIf { it.height() >= minVisiblePx }
      val same = bounds != null && bounds == last
      last = bounds
      seen(bounds)
      node = now
      same
    }
    return node.takeIf { still }
  }

  /** Waits until one of [tags] is on screen and returns it. */
  fun firstOf(vararg tags: String, timeoutMs: Long = UI_TIMEOUT_MS): String {
    var seen: String? = null
    waitUntil("one of ${tags.joinToString()}", timeoutMs) { tags.firstOrNull(::has).also { seen = it } != null }
    return checkNotNull(seen)
  }

  /**
   * Scrolls the list tagged [list] until the node tagged [tag] is on screen, down then up again, until [timeoutMs]:
   * the list may still be filling in (a sync, a check).
   */
  fun scrollTo(list: String, tag: String, timeoutMs: Long = UI_TIMEOUT_MS, why: () -> String = { "" }): UiObject2 {
    val deadline = SystemClock.uptimeMillis() + timeoutMs
    var direction = Direction.DOWN
    while (SystemClock.uptimeMillis() < deadline) {
      try {
        shown(device, tag)?.let { return it }
        device.findObject(By.res(list))
          ?.scrollUntil(direction, Condition<UiObject2, UiObject2?> { shown(it, tag) })
          ?.let { return it }
      } catch (changed: StaleObjectException) {
        // The page changed under the scroll: look again.
      }
      direction = if (direction == Direction.DOWN) Direction.UP else Direction.DOWN
      device.wait(Until.hasObject(By.res(tag)), POLL_MS) // returns as soon as the tag appears
    }
    val reason = why()
    fail("$tag was not on screen within ${timeoutMs / 1000} s" + if (reason.isNotEmpty()) " ($reason)" else "")
  }

  /**
   * Waits for the node tagged [tag], which the node tagged [holder] shows once the screen has loaded it, and returns
   * it, standing still while the screen loads: [list] is scrolled to give [holder] room (its top near the top of the
   * list, [makeRoom]), then the screen is only read until [tag] appears; it is scrolled again only when [holder] has
   * lost that room (a block above it grew and pushed it down). A time measured to the moment [tag] shows (a cold
   * start's time to full display) then holds as few of the test's own gestures as it can, each of them traced as
   * [WAIT_SCROLL_SECTION] so a benchmark can tell whether one fell inside that time: [scrollTo] runs down the whole
   * list and back up at every look, and those flings would compete with the load being measured. Once [tag] is there,
   * any scroll it takes to see it whole comes after that moment.
   */
  fun awaitInside(list: String, holder: String, tag: String, timeoutMs: Long = UI_TIMEOUT_MS): UiObject2 {
    val deadline = SystemClock.uptimeMillis() + timeoutMs
    // The list could not bring [holder] higher: [holder] then has the rest of the screen below it.
    var atEnd = false
    while (true) {
      val left = deadline - SystemClock.uptimeMillis()
      if (left <= 0) fail("$tag did not appear in $holder within ${timeoutMs / 1000} s")
      try {
        val found = device.findObject(By.res(tag))
        if (found != null) {
          return if (found.visibleBounds.height() >= minVisiblePx) found else scrollTo(list, tag, left)
        }
        if (!hasRoom(list, holder, atEnd)) atEnd = !makeRoom(list, holder, left)
      } catch (changed: StaleObjectException) {
        // The page changed while it was read: look again.
      }
      device.wait(Until.hasObject(By.res(tag)), minOf(left, POLL_MS)) // returns as soon as the tag appears
    }
  }

  /**
   * Whether the node tagged [holder] shows with room below its top for what it will show: its top in the upper half
   * of the list tagged [list], or anywhere on screen once the list could not bring it higher ([atEnd]).
   */
  private fun hasRoom(list: String, holder: String, atEnd: Boolean): Boolean {
    val node = shown(device, holder) ?: return false
    if (atEnd) return true
    val page = device.findObject(By.res(list))?.visibleBounds ?: return false
    return node.visibleBounds.top <= page.centerY()
  }

  /**
   * Brings the node tagged [holder] on screen ([scrollTo]) and then, in one slow scroll that does not fling, its top to
   * a tenth of the way down the list tagged [list]: the scroll anchoring of a page like Home then keeps it where it
   * is while the blocks above it grow. False when the list ended before [holder]'s top got into the list's upper half.
   */
  private fun makeRoom(list: String, holder: String, timeoutMs: Long): Boolean {
    if (shown(device, holder) == null) gesture { scrollTo(list, holder, timeoutMs) }
    val page = device.findObject(By.res(list)) ?: return false
    val bounds = page.visibleBounds
    val top = shown(device, holder)?.visibleBounds?.top ?: return false
    val distance = top - (bounds.top + bounds.height() / ROOM_FROM_TOP)
    // UiObject2.scroll moves the content by a share of its bounds less the default gesture margins (10 % each side).
    if (distance > 0) gesture { page.scroll(Direction.DOWN, distance / (bounds.height() * SCROLL_SHARE)) }
    return hasRoom(list, holder, atEnd = false)
  }

  /**
   * Runs the gesture [block] traced as [WAIT_SCROLL_SECTION] in this test's process: the gesture and UiAutomator's
   * wait for it to settle (up to a second), while the screen reads around it stay out of the section.
   */
  private fun <T> gesture(block: () -> T): T {
    Trace.beginSection(WAIT_SCROLL_SECTION)
    try {
      return block()
    } finally {
      Trace.endSection()
    }
  }

  /**
   * Runs [block] with UiAutomator's wait for an idle screen before each read turned off. A playing short changes the
   * screen all the time, so each read would first wait out the idle timeout (10 s), and a short of a few seconds
   * would be over between two reads.
   */
  fun <T> withoutIdleWait(block: () -> T): T {
    val configurator = Configurator.getInstance()
    val idleTimeout = configurator.waitForIdleTimeout
    configurator.waitForIdleTimeout = 0
    try {
      return block()
    } finally {
      configurator.waitForIdleTimeout = idleTimeout
    }
  }

  /**
   * Scrolls to [tag] and taps it once it stands still ([settled]), until [timeoutMs]. A page that is still filling in
   * (Home during the first sync, its status card growing and its blocks arriving) moves the node, and may move it out
   * of sight: then it is scrolled to again.
   */
  fun tap(list: String, tag: String, timeoutMs: Long = UI_TIMEOUT_MS) {
    val deadline = SystemClock.uptimeMillis() + timeoutMs
    while (true) {
      val left = (deadline - SystemClock.uptimeMillis()).coerceAtLeast(POLL_MS)
      scrollTo(list, tag, left)
      val node = settledOrNull(tag, minOf(left, UI_TIMEOUT_MS))
      if (node != null) {
        node.click()
        device.waitForIdle()
        return
      }
      if (SystemClock.uptimeMillis() >= deadline) {
        fail("$tag did not stand still on screen within ${timeoutMs / 1000} s")
      }
    }
  }

  /** Puts [text] into the field tagged [tag] (the tag may sit on the field's frame, the editable node inside it). */
  fun type(list: String, tag: String, text: String) {
    val node = scrollTo(list, tag)
    val field = if (node.className == EditText::class.java.name) {
      node
    } else {
      node.findObject(By.clazz(EditText::class.java)) ?: node
    }
    field.text = text
    device.waitForIdle()
  }

  /**
   * The current value of the range (a progress bar's or a slider's) of the node tagged [tag] that shows on screen, or
   * null when none does: a page next to the current one may be composed with its own node, out of sight.
   */
  fun rangeNow(tag: String): Float? = try {
    device.findObjects(By.res(tag))
      .filter { it.visibleBounds.height() >= minVisiblePx }
      .maxByOrNull { it.visibleBounds.height() }
      ?.accessibilityNodeInfo?.rangeInfo?.current
  } catch (changed: StaleObjectException) {
    null
  }

  /** The text of the node tagged [tag], or null when it is not on screen. */
  fun text(tag: String): String? = try {
    device.findObject(By.res(tag))?.text
  } catch (changed: StaleObjectException) {
    null
  }

  /** Every text and content description of the node tagged [tag] and of the nodes inside it ("" when absent). */
  fun words(tag: String): String = try {
    wordsNow(tag).orEmpty()
  } catch (changed: StaleObjectException) {
    ""
  }

  /**
   * [words] of the node tagged [tag], or null when it is not on screen; a node that changes while it is read throws
   * [StaleObjectException], which the waits ([holds]) count as "not yet".
   */
  fun wordsNow(tag: String): String? =
    device.findObject(By.res(tag))?.let { node -> buildList { collect(node) }.distinct().joinToString(" ") }

  private fun MutableList<String>.collect(node: UiObject2) {
    node.text?.takeIf { it.isNotBlank() }?.let(::add)
    node.contentDescription?.takeIf { it.isNotBlank() }?.let(::add)
    node.children.forEach { collect(it) }
  }

  /**
   * Whether [condition] holds within [timeoutMs], polling the screen; a node that changes while it is read counts as
   * not yet.
   */
  fun holds(timeoutMs: Long, condition: () -> Boolean): Boolean = device.wait(
    Condition<UiDevice, Boolean> {
      try {
        condition()
      } catch (changed: StaleObjectException) {
        false
      }
    },
    timeoutMs,
  ) == true

  /** Waits until [condition] holds ([holds]); on a timeout the failure says what [seen] read last. */
  fun waitUntil(what: String, timeoutMs: Long = UI_TIMEOUT_MS, seen: () -> String = { "" }, condition: () -> Boolean) {
    if (holds(timeoutMs, condition)) return
    val last = try {
      seen()
    } catch (changed: StaleObjectException) {
      ""
    }
    fail("$what: not seen within ${timeoutMs / 1000} s" + if (last.isNotEmpty()) "; last seen: $last" else "")
  }

  /**
   * Runs [action] and returns once the node tagged [tag] shows, the time between the two traced as the section
   * [section] of this test's process (Macrobenchmark traces it too, and `TraceSectionMetric` reads it). The screen is
   * read on every accessibility event, and at least every [EVENT_WAIT_MS] without one; UiAutomator's own wait for an
   * idle screen before each read (half a second with no event) is off meanwhile, since the section would count it.
   * The app's accessibility events trail its frames by up to one of Compose's 100 ms event windows, so the section is
   * an upper bound of the time to the frame that showed the node.
   */
  fun timed(section: String, tag: String, timeoutMs: Long = UI_TIMEOUT_MS, action: () -> Unit) {
    val configurator = Configurator.getInstance()
    val idleTimeout = configurator.waitForIdleTimeout
    val automation = InstrumentationRegistry.getInstrumentation().getUiAutomation(configurator.uiAutomationFlags)
    val showsNow = {
      try {
        shown(device, tag) != null
      } catch (changed: StaleObjectException) {
        false
      }
    }
    var seen = false
    configurator.waitForIdleTimeout = 0
    Trace.beginSection(section)
    try {
      val deadline = SystemClock.uptimeMillis() + timeoutMs
      var command = action
      while (!seen && SystemClock.uptimeMillis() < deadline) {
        seen = try {
          automation.executeAndWaitForEvent({ command() }, { showsNow() }, EVENT_WAIT_MS)
          true
        } catch (quiet: TimeoutException) {
          showsNow()
        }
        command = {}
      }
    } finally {
      Trace.endSection()
      configurator.waitForIdleTimeout = idleTimeout
    }
    if (!seen) fail("$tag did not appear within ${timeoutMs / 1000} s")
  }

  /** The node tagged [tag] inside [scope] when enough of it shows to read or tap it. */
  private fun shown(scope: Searchable, tag: String): UiObject2? =
    scope.findObject(By.res(tag))?.takeIf { it.visibleBounds.height() >= minVisiblePx }

  /** Fails with [message] and the tags on screen. */
  fun fail(message: String): Nothing {
    // A playing short changes the screen all the time: a few reads, for one that saw it whole.
    val onScreen = (1..FAIL_READS).firstNotNullOfOrNull {
      try {
        device.findObjects(By.res(Pattern.compile(".+"))).mapNotNull { it.resourceName }.distinct().joinToString(", ")
      } catch (changed: StaleObjectException) {
        null
      }
    } ?: "(the screen changed while it was read)"
    throw AssertionError("$message\nOn screen: $onScreen")
  }

  companion object {
    const val LAUNCH_TIMEOUT_MS = 30_000L
    const val UI_TIMEOUT_MS = 15_000L

    /** Pairing: a hello at the typed address, the pair call, the identity proof and a signed health. */
    const val PAIR_TIMEOUT_MS = 45_000L

    /** The first sync of twenty clips: the catalogue, then each study pack downloaded and verified. */
    const val LIBRARY_TIMEOUT_MS = 240_000L
    const val POLL_MS = 1_000L

    /** The trace section of each scroll gesture [awaitInside] makes before its node appears (test's process). */
    const val WAIT_SCROLL_SECTION = "testScrollWhileWaiting"

    /** [makeRoom] brings a node's top to this fraction of the list's height from its top (1 / 10). */
    private const val ROOM_FROM_TOP = 10

    /** The share of a list's height that a scroll of 100 % moves its content: its bounds less two 10 % margins. */
    private const val SCROLL_SHARE = 0.8f

    /** A timed wait reads the screen at least this often when no accessibility event comes ([timed]). */
    private const val EVENT_WAIT_MS = 50L
    private const val FAIL_READS = 5

    /** A node counts as on screen when this much of it shows (a line of text, a third of a 48 dp target). */
    private const val MIN_VISIBLE_DP = 16
  }
}
