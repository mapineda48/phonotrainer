package com.mapineda48.phonotrainer.qasmoke

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.Intent
import android.content.res.Resources
import android.net.Uri
import android.os.SystemClock
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.EditText
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.Condition
import androidx.test.uiautomator.Direction
import androidx.test.uiautomator.Searchable
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.util.regex.Pattern

/**
 * The black box's robot (architecture 21.6): it drives the unmodified `qa` APK through the screen only, finding every
 * node by the test tags the app exposes as resource ids ([AppTags]) and reading the app's words from its own string
 * resources by name, never from text written here. Each action returns once its effect is on screen; every wait has a
 * timeout and polls the screen, never sleeps, and a failure says what was on screen.
 */
internal class QaRobot {
  private val instrumentation = InstrumentationRegistry.getInstrumentation()
  val device: UiDevice = UiDevice.getInstance(instrumentation)
  private val appResources: Resources by lazy {
    instrumentation.context.packageManager.getResourcesForApplication(AppTags.APP)
  }
  private val minVisiblePx = (MIN_VISIBLE_DP * instrumentation.context.resources.displayMetrics.density).toInt()

  // --- Starting ---

  /**
   * A first launch from the launcher, with the app's data cleared. Notifications are allowed first: the app asks for
   * them after its first request, and the system's dialog would cover the app.
   */
  fun startFresh() {
    val cleared = device.executeShellCommand("pm clear ${AppTags.APP}")
    check(cleared.trim() == "Success") { "pm clear answered: $cleared" }
    device.executeShellCommand("pm grant ${AppTags.APP} android.permission.POST_NOTIFICATIONS")
    device.pressHome()
    launch()
  }

  /** Starts the app from the launcher's intent, in a new task (its data, a pairing included, stays). */
  fun launch() {
    val launch = checkNotNull(instrumentation.context.packageManager.getLaunchIntentForPackage(AppTags.APP)) {
      "${AppTags.APP} has no launcher activity"
    }
    launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
    instrumentation.context.startActivity(launch)
    if (!device.wait(Until.hasObject(By.pkg(AppTags.APP).depth(0)), LAUNCH_TIMEOUT_MS)) fail("the app did not start")
  }

  /**
   * Shares [uri] of [type] into the app as another app does: `ACTION_SEND` to the app's package with a read grant on
   * the stream (the system's chooser would offer the same activity).
   */
  fun share(uri: Uri, type: String) {
    val send = Intent(Intent.ACTION_SEND)
      .setType(type)
      .setPackage(AppTags.APP)
      .putExtra(Intent.EXTRA_STREAM, uri)
      .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    send.clipData = ClipData.newRawUri(null, uri)
    instrumentation.context.startActivity(send)
  }

  /**
   * Shares the test APK's synthetic WAV ([SyntheticAudioProvider]) into the share sheet and taps "Analyze" (the
   * computer is connected): the sheet reads the file, copies it into the device queue, says "Added" and closes by
   * itself two seconds later. It may first ask whether to notify (F-23): "Not now".
   */
  fun shareTheSyntheticRecording() {
    share(SyntheticAudioProvider.URI, SyntheticAudioProvider.TYPE)
    find(AppTags.SHARE_SHEET)
    waitUntil("the file read", UI_TIMEOUT_MS, seen = { "the sheet said: " + words(AppTags.SHARE_NOTICE) }) {
      has(AppTags.SHARE_PRIMARY)
    }
    tapWhenEnabled(null, AppTags.SHARE_PRIMARY)
    val notNow = string("share_not_now")
    waitUntil("the sheet done", UI_TIMEOUT_MS) {
      device.findObject(By.text(notNow))?.click()
      has(AppTags.SHARE_DONE) || !has(AppTags.SHARE_SHEET)
    }
  }

  /** Starts the app and opens the page of the request in the Library's "In progress" group, once it is there. */
  fun openTheRequestInProgress(timeoutMs: Long) {
    launch()
    find(AppTags.HOME)
    tap(AppTags.HOME_PAGE, AppTags.HOME_LIBRARY)
    find(AppTags.LIBRARY)
    val row = findPrefixed(AppTags.LIBRARY_REQUEST_PREFIX, timeoutMs)
    (row.findObject(By.res(AppTags.REQUEST_OPEN)) ?: row).click()
    find(AppTags.REQUEST_DETAIL)
  }

  /**
   * From a fresh start: "Skip" on the Welcome, then Connect with the fake computer's address typed (discovery does not
   * cross the emulator's network, server-contract 12), a fresh code from the harness, and "Go to Home".
   */
  fun pairFromFirstLaunch(computer: HostComputer.Computer) {
    startFresh()
    find(AppTags.SKIP, LAUNCH_TIMEOUT_MS).click()
    find(AppTags.CONNECT)
    tap(AppTags.CONNECT_PAGE, AppTags.ENTER_ADDRESS)
    type(AppTags.CONNECT_PAGE, AppTags.ADDRESS, computer.address)
    tap(AppTags.CONNECT_PAGE, AppTags.CHECK)
    // The check is a hello at that address; once the computer answers it is selected and the code section opens.
    val code = scrollTo(AppTags.CONNECT_PAGE, AppTags.CODE, PAIR_TIMEOUT_MS) {
      "the address check said \"${words(AppTags.ADDRESS_RESULT)}\"" +
        if (device.hasObject(By.res(AppTags.NOT_ON_WIFI))) "; the app says the emulator is not on Wi-Fi" else ""
    }
    code.setText(HostComputer.newPairingCode())
    tap(AppTags.CONNECT_PAGE, AppTags.CONNECT_BUTTON)
    scrollTo(AppTags.CONNECT_PAGE, AppTags.SUCCESS, PAIR_TIMEOUT_MS) {
      "the code said \"${words(AppTags.CODE_ERROR)}\""
    }
    tap(AppTags.CONNECT_PAGE, AppTags.SUCCESS_ACTION)
    find(AppTags.HOME)
  }

  // --- Finding and acting ---

  /** Waits for the node tagged [tag]. */
  fun find(tag: String, timeoutMs: Long = UI_TIMEOUT_MS): UiObject2 = find(By.res(tag), tag, timeoutMs)

  /** Waits for the first node whose tag starts with [prefix] (a tag that carries an id the black box cannot know). */
  fun findPrefixed(prefix: String, timeoutMs: Long = UI_TIMEOUT_MS): UiObject2 =
    find(By.res(Pattern.compile(Pattern.quote(prefix) + ".+")), "$prefix…", timeoutMs)

  private fun find(selector: BySelector, what: String, timeoutMs: Long): UiObject2 =
    device.wait(Until.findObject(selector), timeoutMs) ?: fail("$what did not appear within ${timeoutMs / 1000} s")

  fun has(tag: String): Boolean = device.hasObject(By.res(tag))

  /** Whether a node whose tag starts with [prefix] is on screen. */
  fun hasPrefixed(prefix: String): Boolean = device.hasObject(By.res(Pattern.compile(Pattern.quote(prefix) + ".+")))

  /**
   * Scrolls the list tagged [list] (the app's first scrollable node when null) until the node tagged [tag] is on
   * screen, down then up again, until [timeoutMs]: the list may still be filling in (a sync, a check).
   */
  fun scrollTo(list: String?, tag: String, timeoutMs: Long = UI_TIMEOUT_MS, why: () -> String = { "" }): UiObject2 {
    val deadline = SystemClock.uptimeMillis() + timeoutMs
    var direction = Direction.DOWN
    while (SystemClock.uptimeMillis() < deadline) {
      try {
        shown(device, tag)?.let { return it }
        val container = device.findObject(if (list != null) By.res(list) else By.pkg(AppTags.APP).scrollable(true))
        container?.scrollUntil(direction, Condition<UiObject2, UiObject2?> { shown(it, tag) })?.let { return it }
      } catch (changed: StaleObjectException) {
        // The page changed under the scroll: look again.
      }
      direction = if (direction == Direction.DOWN) Direction.UP else Direction.DOWN
      // Not there yet: wait for the page to change (this returns as soon as the tag appears).
      device.wait(Until.hasObject(By.res(tag)), POLL_MS)
    }
    val reason = why()
    fail("$tag was not on screen within ${timeoutMs / 1000} s" + if (reason.isNotEmpty()) " ($reason)" else "")
  }

  /**
   * Scrolls to [tag] and taps it. A node redrawn between being found and being tapped (a status card whose counts
   * change) is found again: UiAutomator refuses the stale node before it sends any tap.
   */
  fun tap(list: String?, tag: String, timeoutMs: Long = UI_TIMEOUT_MS) {
    val deadline = SystemClock.uptimeMillis() + timeoutMs
    while (true) {
      try {
        scrollTo(list, tag, (deadline - SystemClock.uptimeMillis()).coerceAtLeast(POLL_MS)).click()
        break
      } catch (changed: StaleObjectException) {
        if (SystemClock.uptimeMillis() >= deadline) fail("$tag kept changing for ${timeoutMs / 1000} s")
      }
    }
    device.waitForIdle()
  }

  /** Scrolls to [tag], waits until it is enabled and taps it; [why] says what was on screen when it never came. */
  fun tapWhenEnabled(list: String?, tag: String, timeoutMs: Long = UI_TIMEOUT_MS, why: () -> String = { "" }) {
    waitUntil("$tag enabled", timeoutMs) { scrollTo(list, tag, timeoutMs, why).isEnabled }
    tap(list, tag)
  }

  /**
   * Taps [confirm] in the dialog that shows [anchor], a text only that dialog shows (its title, its body, or [confirm]
   * itself), and waits until it is gone. A dialog is a window of its own, whose test tags the app does not expose as
   * resource ids; the page under it may have a button with the same words ("Remove"), so the button is looked for
   * only inside the dialog.
   */
  fun confirmDialog(confirm: String, anchor: String = confirm) {
    val dialog = find(By.hasDescendant(By.text(anchor)), "a dialog with \"$anchor\"", UI_TIMEOUT_MS)
    val button = dialog.findObject(By.text(confirm)) ?: fail("the dialog with \"$anchor\" has no \"$confirm\"")
    button.click()
    if (!device.wait(Until.gone(By.text(anchor)), UI_TIMEOUT_MS)) fail("the dialog with \"$anchor\" stayed open")
  }

  /** Presses Back until the node tagged [tag] is on screen (a destination further down the back stack). */
  fun backTo(tag: String) {
    repeat(MAX_BACKS) {
      if (device.wait(Until.hasObject(By.res(tag)), POLL_MS)) return
      device.pressBack()
    }
    find(tag)
  }

  /** Puts [text] into the field tagged [tag] (the tag may sit on the field's frame, the editable node inside it). */
  fun type(list: String?, tag: String, text: String) {
    val node = scrollTo(list, tag)
    val editable = node.className == EditText::class.java.name
    val field = if (editable) node else node.findObject(By.clazz(EditText::class.java)) ?: node
    field.setText(text)
    device.waitForIdle()
  }

  /** Dismisses the first visit's coach marks one by one ("Got it"), as a learner does (spec F-01 item 4). */
  fun dismissCoachMarks() {
    repeat(COACH_MARKS) {
      val gotIt = device.wait(Until.findObject(By.res(AppTags.COACH_GOT_IT)), POLL_MS) ?: return
      gotIt.click()
      device.waitForIdle()
    }
  }

  // --- Reading ---

  /** Every text and content description of the node tagged [tag] and of the nodes inside it ("" when absent). */
  fun words(tag: String): String = try {
    device.findObject(By.res(tag))?.let(::words).orEmpty()
  } catch (changed: StaleObjectException) {
    ""
  }

  fun words(node: UiObject2): String = phrases(node).joinToString(" ")

  /**
   * Each text and content description of [node] and of the nodes inside it, in tree order. A merged node's own label
   * (a `contentDescription` set with `mergeDescendants`, what a screen reader says) is one of them, whether the
   * accessibility tree reports it on the node itself, as its text or on an inner node.
   */
  fun phrases(node: UiObject2): List<String> = buildList { collect(node) }.distinct()

  private fun MutableList<String>.collect(node: UiObject2) {
    node.text?.takeIf { it.isNotBlank() }?.let(::add)
    node.contentDescription?.takeIf { it.isNotBlank() }?.let(::add)
    node.children.forEach { collect(it) }
  }

  /** The current value of the progress range of the node tagged [tag] (a slider, a progress bar), or null. */
  fun progress(tag: String): Float? {
    val root = instrumentation.uiAutomation.rootInActiveWindow ?: return null
    return firstTagged(root, tag)?.rangeInfo?.current
  }

  private fun firstTagged(node: AccessibilityNodeInfo, tag: String): AccessibilityNodeInfo? {
    if (node.viewIdResourceName == tag && node.rangeInfo != null) return node
    for (index in 0 until node.childCount) {
      node.getChild(index)?.let { child -> firstTagged(child, tag)?.let { return it } }
    }
    return null
  }

  /**
   * One of the app's strings, by its resource name, with [args]. The black box has no R class of the app; a string
   * that resource shrinking removed or a rename fails here by name.
   */
  @SuppressLint("DiscouragedApi")
  fun string(name: String, vararg args: Any): String {
    val id = appResources.getIdentifier(name, "string", AppTags.APP)
    check(id != 0) { "the app has no string resource \"$name\"" }
    return appResources.getString(id, *args)
  }

  // --- Waiting ---

  /**
   * Waits until [condition] holds, polling the screen; a node that changes while it is read counts as not yet. On a
   * timeout the failure says what [seen] read last.
   */
  fun waitUntil(what: String, timeoutMs: Long = UI_TIMEOUT_MS, seen: () -> String = { "" }, condition: () -> Boolean) {
    val held = device.wait(
      Condition<UiDevice, Boolean> {
        try {
          condition()
        } catch (changed: StaleObjectException) {
          false
        }
      },
      timeoutMs,
    )
    if (held == true) return
    val last = try {
      seen()
    } catch (changed: StaleObjectException) {
      ""
    }
    fail("$what: not seen within ${timeoutMs / 1000} s" + if (last.isNotEmpty()) "; last seen: $last" else "")
  }

  /** The node tagged [tag] inside [scope] when enough of it shows to read or tap it. */
  private fun shown(scope: Searchable, tag: String): UiObject2? =
    scope.findObject(By.res(tag))?.takeIf { it.visibleBounds.height() >= minVisiblePx }

  /** Fails with [message] and the tags on screen, so a run on the managed device says where it stood. */
  fun fail(message: String): Nothing {
    val onScreen = try {
      device.findObjects(By.res(Pattern.compile(".+"))).mapNotNull { it.resourceName }.distinct().joinToString(", ")
    } catch (changed: StaleObjectException) {
      "(the screen changed while it was read)"
    }
    throw AssertionError("$message\nOn screen: $onScreen")
  }

  companion object {
    const val LAUNCH_TIMEOUT_MS = 30_000L
    const val UI_TIMEOUT_MS = 15_000L

    /** Pairing: a hello at the typed address, the pair call, the identity proof and a signed health. */
    const val PAIR_TIMEOUT_MS = 45_000L
    const val POLL_MS = 1_000L

    /** Sharing, copying and uploading a file until its request shows in the Library's "In progress" group. */
    const val PROGRESS_TIMEOUT_MS = 60_000L

    /** A node counts as on screen when this much of it shows (a line of text, a third of a 48 dp target). */
    private const val MIN_VISIBLE_DP = 16
    private const val COACH_MARKS = 4
    private const val MAX_BACKS = 6
  }
}
