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
import com.mapineda48.phonotrainer.core.testing.a11y.A11yAudit
import com.mapineda48.phonotrainer.e2e.PhonoRobot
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
   * and the popups over the screen are.
   */
  fun audit(where: String) {
    compose.waitForIdle()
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
  }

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

  fun waitForTag(tag: String, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) {
    compose.waitUntil(timeoutMs) { has(tag) }
  }

  fun waitForNoTag(tag: String, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) {
    compose.waitUntil(timeoutMs) { !has(tag) }
  }

  fun waitFor(matcher: SemanticsMatcher, timeoutMs: Long = PhonoRobot.TIMEOUT_MS) {
    compose.waitUntil(timeoutMs) { exists(matcher) }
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
    val playing = hasTestTag(WatchTags.PLAY_PAUSE) and hasContentDescription(words(WatchR.string.watch_pause))
    if (exists(playing)) {
      compose.onAllNodes(playing, useUnmergedTree = true).onFirst().performSemanticsAction(SemanticsActions.OnClick)
      compose.waitForIdle()
    }
  }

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
}
