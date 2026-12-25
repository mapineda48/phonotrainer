package com.mapineda48.phonotrainer.e2e.connect

import android.content.ClipboardManager
import android.content.Context
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.feature.connect.ConnectTags
import com.mapineda48.phonotrainer.feature.onboarding.OnboardingTags
import java.util.regex.Pattern

/**
 * The robot of the Welcome, Connect and Connection details (work-plan WP-13; architecture 21.5), on top of the façade
 * [PhonoRobot]. Every action returns once its effect is on screen. WP-19's flows reuse it: walk the Welcome, type
 * the code of a computer as a learner does and answer about the digits, read Connection details.
 */
@OptIn(ExperimentalTestApi::class)
class ConnectRobot(private val compose: ComposeTestRule, val phono: PhonoRobot) {
  private val app: Context = InstrumentationRegistry.getInstrumentation().targetContext

  // --- Welcome ---

  fun waitForWelcome(): ConnectRobot {
    phono.waitForTag(OnboardingTags.WELCOME)
    return this
  }

  /** The Welcome's kicker and title as read together ("1 OF 3 Hear English as it's really spoken"). */
  fun welcomeTitle(): String = text(OnboardingTags.PAGE_TITLE)

  fun next() = phono.tap(OnboardingTags.NEXT)

  fun skip() = phono.tap(OnboardingTags.SKIP)

  fun getStarted() = phono.tap(OnboardingTags.GET_STARTED)

  /** Whether a runtime permission dialog of the system is on screen (none may appear before Connect, F-01-AC1). */
  fun permissionDialogShown(): Boolean = phono.device.hasObject(By.pkg(PERMISSION_CONTROLLER))

  // --- Connect ---

  fun waitForConnect(): ConnectRobot {
    phono.waitForTag(ConnectTags.PAGE)
    return this
  }

  /** Scrolls Connect (or Connection details, [list]) to the node tagged [tag]. */
  fun scrollTo(tag: String, list: String = ConnectTags.PAGE) {
    phono.waitForTag(list)
    compose.onNodeWithTag(list).performScrollToNode(hasTestTag(tag))
    compose.waitForIdle()
  }

  /** Scrolls to [tag] and taps it. */
  fun tapIn(tag: String, list: String = ConnectTags.PAGE) {
    scrollTo(tag, list)
    compose.onNodeWithTag(tag).performClick()
    compose.waitForIdle()
  }

  fun notNow() = tapIn(ConnectTags.NOT_NOW)

  /**
   * Types the code that the computer shows (as a paste does) and taps "Connect". The page is a lazy list, which composes
   * only what is on screen, so it is scrolled to each.
   */
  fun enterCodeAndConnect(code: String) {
    scrollTo(ConnectTags.CODE)
    // The tag sits on the field's frame; the text goes to the editable node inside it.
    compose.onNode(hasSetTextAction() and hasAnyAncestor(hasTestTag(ConnectTags.CODE))).performTextReplacement(code)
    compose.waitForIdle()
    tapIn(ConnectTags.CONNECT)
  }

  /** Waits for the six digits and returns them, as the learner reads them ("482 913"). */
  fun waitForDigits(): String {
    compose.waitUntilAtLeastOneExists(hasTestTag(ConnectTags.DIGITS), PAIR_TIMEOUT_MS)
    return compose.onNodeWithTag(ConnectTags.DIGITS).fetchSemanticsNode().config[SemanticsProperties.Text].single().text
  }

  /** Waits until the node tagged [tag] says [words], scrolling the page to it each time (it may be below the fold). */
  fun waitForWords(tag: String, words: String, list: String = ConnectTags.PAGE, timeoutMs: Long = PAIR_TIMEOUT_MS) {
    compose.waitUntil(timeoutMs) {
      runCatching {
        scrollTo(tag, list)
        text(tag).contains(words)
      }.getOrDefault(false)
    }
  }

  fun waitForSuccess() {
    compose.waitUntilAtLeastOneExists(hasTestTag(ConnectTags.SUCCESS), PAIR_TIMEOUT_MS)
  }

  // --- Reading ---

  /** Every text and content description of the node tagged [tag] and of the nodes inside it. */
  fun text(tag: String): String =
    compose.onAllNodes(hasTestTag(tag) or SemanticsMatcher("inside $tag") { it.hasAncestorTagged(tag) }, useUnmergedTree = true)
      .fetchSemanticsNodes()
      .flatMap { node ->
        node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } +
          node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()
      }
      .distinct()
      .joinToString(" ")

  /** What TalkBack reads of the node tagged [tag] (its merged words). */
  fun spoken(tag: String): String {
    val node = compose.onNodeWithTag(tag).fetchSemanticsNode()
    return (node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } +
      node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()).joinToString(" ")
  }

  /** The text on the clipboard, read in the app's own process while it is in front. */
  fun clipboardText(): String {
    var text = ""
    InstrumentationRegistry.getInstrumentation().runOnMainSync {
      val clip = app.getSystemService(ClipboardManager::class.java).primaryClip
      text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(app)?.toString().orEmpty()
    }
    return text
  }

  fun words(id: Int, vararg args: Any): String = app.getString(id, *args)

  private fun SemanticsNode.hasAncestorTagged(tag: String): Boolean {
    var node = parent
    while (node != null) {
      if (node.config.getOrNull(SemanticsProperties.TestTag) == tag) return true
      node = node.parent
    }
    return false
  }

  companion object {
    /** Pairing is a key made in the keystore, a handshake and two requests against the in-process computer. */
    const val PAIR_TIMEOUT_MS = 20_000L

    /** The system's permission dialogs (AOSP and Google builds). */
    val PERMISSION_CONTROLLER: Pattern = Pattern.compile(".*permissioncontroller.*")
  }
}
