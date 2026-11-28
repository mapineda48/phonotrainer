package com.mapineda48.phonotrainer.e2e.a11y

import android.content.Context
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.platform.app.InstrumentationRegistry
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import com.mapineda48.phonotrainer.core.testing.a11y.A11yAudit
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.feature.connect.ConnectTags
import com.mapineda48.phonotrainer.feature.watch.R as WatchR
import com.mapineda48.phonotrainer.feature.watch.WatchTags

/**
 * The robot of the accessibility sweep (work-plan WP-19, SC-12; architecture 18): it brings each destination, tab,
 * dialog and sheet of the app on screen through the real shell and runs `A11yAudit`'s scrolling audit on it (labels,
 * roles, 48 × 48 dp targets), naming the state it audits. Problems are collected, not thrown at once, so one test
 * reports every state of its destination; [assertClean] fails with all of them.
 */
@OptIn(ExperimentalTestApi::class)
class SweepRobot(private val compose: ComposeTestRule, val phono: PhonoRobot) {
  private val app: Context = InstrumentationRegistry.getInstrumentation().targetContext
  private val found = mutableListOf<String>()

  /** The states audited so far, in order. */
  val audited = mutableListOf<String>()

  /** The words of a string resource of the app (nodes are found by tag or by resource, never by literal text). */
  fun words(id: Int, vararg args: Any): String = app.getString(id, *args)

  /**
   * Audits what is on screen now as [where] ("Settings, the Mix sheet"). While a modal window is open (a sheet or a
   * dialog), what lies beneath it is out of everyone's reach and is audited in its own state, so only the modal window
   * and the popups over the screen are; a sheet that opened half way is expanded first ([expandSheets]).
   */
  fun audit(where: String) {
    compose.waitForIdle()
    val expanded = expandSheets()
    audited += where
    val roots = compose.onAllNodes(isRoot()).fetchSemanticsNodes(atLeastOneRootRequired = false)
    val modal = roots.filter(MaterialChrome::isModal).map { it.id }.toSet()
    val beneath = { node: SemanticsNode ->
      val root = rootOf(node)
      modal.isNotEmpty() && root.id !in modal && !MaterialChrome.isPopup(root)
    }
    A11yAudit.scrollingProblems(
      compose,
      compose.density,
      roles = true,
      skip = { KnownDefects.skip(it) || beneath(it) },
      noRoleNeeded = MaterialChrome::needsNoRole,
    )
      .forEach { found += "$where: $it" }
    collapse(expanded)
  }

  /**
   * A modal bottom sheet with tall content opens half way (Material 3's partially expanded state) and its drag handle
   * offers "Expand", as TalkBack reads it. Each such sheet is expanded before the audit, as a learner drags it up: what
   * it holds below the screen's edge is then in view, or in the sheet's own scroll container, which the walk moves.
   * Returns the drag handles it used.
   */
  private fun expandSheets(): List<Int> {
    val handles = SemanticsMatcher.keyIsDefined(SemanticsActions.Expand) and SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss)
    val expanded = compose.onAllNodes(handles).fetchSemanticsNodes(atLeastOneRootRequired = false).map { it.id }
    expanded.forEach { id -> handle(id).performSemanticsAction(SemanticsActions.Expand) }
    compose.waitForIdle()
    return expanded
  }

  /**
   * Puts each sheet [expandSheets] expanded back half way, as the test opened it: Back on an expanded sheet only takes
   * it half way (Material 3), and the test's Back is meant to close it.
   */
  private fun collapse(handles: List<Int>) {
    handles.forEach { id ->
      val node = handle(id)
      if (runCatching { SemanticsActions.Collapse in node.fetchSemanticsNode().config }.getOrDefault(false)) {
        node.performSemanticsAction(SemanticsActions.Collapse)
      }
    }
    compose.waitForIdle()
  }

  private fun handle(id: Int) = compose.onNode(SemanticsMatcher("the drag handle $id") { it.id == id })

  private fun rootOf(node: SemanticsNode): SemanticsNode {
    var root = node
    while (true) root = root.parent ?: return root
  }

  /** Fails with every problem the audits of this test found. */
  fun assertClean() {
    check(found.isEmpty()) {
      "Accessibility sweep (SC-12) failed on ${found.size} problem(s):\n" + found.joinToString("\n") { "- $it" } +
        "\nStates audited: ${audited.joinToString("; ")}"
    }
  }

  fun has(tag: String): Boolean = compose.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

  fun waitForTag(tag: String, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) = waitUntil("a node tagged $tag", timeoutMs) { has(tag) }

  fun waitForNoTag(tag: String, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) =
    waitUntil("no node tagged $tag", timeoutMs) { !has(tag) }

  fun waitFor(matcher: SemanticsMatcher, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) =
    waitUntil("a node ${matcher.description}", timeoutMs) { exists(matcher) }

  fun waitForNone(matcher: SemanticsMatcher, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) =
    waitUntil("no node ${matcher.description}", timeoutMs) { !exists(matcher) }

  /**
   * Waits until [condition] holds. Every state a sweep test names is waited for, never audited only if it happens to
   * show, so a state that does not come fails the test, naming what was awaited and the states audited before it.
   */
  private fun waitUntil(what: String, timeoutMs: Long, condition: () -> Boolean) {
    try {
      compose.waitUntil(timeoutMs) { condition() }
    } catch (timedOut: ComposeTimeoutException) {
      throw AssertionError("Waited $timeoutMs ms for $what; states audited before: ${audited.joinToString("; ")}", timedOut)
    }
  }

  /** Brings the first node tagged [tag] into view (when a scroll container holds it) and taps it. */
  fun tap(tag: String) = tapMatching(hasTestTag(tag))

  /**
   * Brings the first node [matcher] finds into view and taps it. A lazy list composes only the rows in view, so when no
   * such node is composed yet each lazy list on screen is scrolled to it in turn.
   */
  fun tapMatching(matcher: SemanticsMatcher) {
    reveal(matcher)
    val node = compose.onAllNodes(matcher, useUnmergedTree = true).onFirst()
    runCatching { node.performScrollTo() }
    node.performClick()
    compose.waitForIdle()
  }

  /** Waits until a node tagged [tag] is composed, scrolling the lazy list that holds it (see [reveal]). */
  fun reveal(tag: String, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) = reveal(hasTestTag(tag), timeoutMs)

  /**
   * Waits until a node [matcher] finds is composed. A lazy list composes only the rows in view, so while there is none
   * each lazy list on screen is scrolled to one in turn.
   */
  fun reveal(matcher: SemanticsMatcher, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) {
    val misses = mutableListOf<String>()
    try {
      compose.waitUntil(timeoutMs) { exists(matcher) || scrollAnyListTo(matcher, misses) }
    } catch (timedOut: ComposeTimeoutException) {
      throw AssertionError("No node ${matcher.description} came into view; the lazy lists said: ${misses.distinct()}", timedOut)
    }
  }

  private fun exists(matcher: SemanticsMatcher): Boolean =
    compose.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

  /** Scrolls the first lazy list on screen that holds a node [matcher] finds to it; false when none does. */
  private fun scrollAnyListTo(matcher: SemanticsMatcher, misses: MutableList<String>): Boolean {
    val lists = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.ScrollToIndex)).fetchSemanticsNodes()
    if (lists.isEmpty()) misses += "no lazy list on screen"
    return lists.any { list ->
      val tag = list.config.getOrNull(SemanticsProperties.TestTag) ?: "untagged ${list.id}"
      val scrolled = runCatching {
        compose.onNode(SemanticsMatcher("the lazy list $tag") { it.id == list.id }).performScrollToNode(matcher)
      }
      scrolled.exceptionOrNull()?.let { misses += "$tag: ${it.message?.lineSequence()?.firstOrNull()}" }
      scrolled.isSuccess && exists(matcher)
    }
  }

  /** [tap], then waits for [shows] (a sheet, a dialog, a page). */
  fun open(tag: String, shows: String) {
    tap(tag)
    waitForTag(shows)
  }

  /** Runs the custom accessibility action [label] of the first node [matcher] finds, as TalkBack offers it. */
  fun customAction(matcher: SemanticsMatcher, label: String) {
    waitFor(matcher)
    val node = compose.onAllNodes(matcher, useUnmergedTree = true).onFirst().fetchSemanticsNode()
    val action = node.config[SemanticsActions.CustomActions].first { it.label == label }
    compose.runOnIdle { action.action() }
    compose.waitForIdle()
  }

  /** Pauses the short on screen if it plays (only the current short says "Pause"), so its card holds still. */
  fun pauseTheShort() {
    if (exists(playing())) {
      compose.onAllNodes(playing(), useUnmergedTree = true).onFirst().performSemanticsAction(SemanticsActions.OnClick)
      compose.waitForIdle()
    }
  }

  /**
   * Waits until the short on screen plays, then pauses it: a short that plays on under an audit moves its captions
   * (they follow the word being said) and, at its end, the feed to the next page.
   */
  fun pauseTheShortOnceItPlays() {
    waitFor(playing())
    pauseTheShort()
    waitForNone(playing())
  }

  private fun playing(): SemanticsMatcher =
    hasTestTag(WatchTags.PLAY_PAUSE) and hasContentDescription(words(WatchR.string.watch_pause))

  /** Runs the click action of the first node [matcher] finds, as TalkBack's double-tap does (nothing can cover it). */
  fun activate(matcher: SemanticsMatcher) {
    reveal(matcher)
    compose.onAllNodes(matcher, useUnmergedTree = true).onFirst().performSemanticsAction(SemanticsActions.OnClick)
    compose.waitForIdle()
  }

  /** The system Back (it closes the sheet, dialog or menu on top); the caller waits for what it closes to go. */
  fun back() {
    phono.back()
  }

  /**
   * Waits until Connect (P-06) in [mode] shows what its search found: this test's fake computer answers it
   * (`FakeDiscovery`), so its row; the new-address mode searches nothing and opens on the address field. Returns the
   * state, to name the audit.
   */
  fun awaitConnectSearch(mode: ConnectMode): String {
    waitForTag(ConnectTags.PAGE)
    return if (mode == ConnectMode.NEW_ADDRESS) {
      reveal(ConnectTags.ADDRESS)
      "the address field"
    } else {
      reveal(ConnectTags.ROW, SEARCH_MS)
      "the computer that answered"
    }
  }

  private companion object {
    /** Discovery listens for 10 s (F-02-AC1); the fake computer answers the first probe. */
    const val SEARCH_MS = 15_000L
  }
}
