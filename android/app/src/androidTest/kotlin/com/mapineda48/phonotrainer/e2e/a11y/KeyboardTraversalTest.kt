package com.mapineda48.phonotrainer.e2e.a11y

import android.view.KeyEvent
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performSemanticsAction
import androidx.navigation3.runtime.NavKey
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.navigation.ClipKey
import com.mapineda48.phonotrainer.core.navigation.ClipTab
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.navigation.SettingsKey
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import com.mapineda48.phonotrainer.feature.home.HomeTags
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import com.mapineda48.phonotrainer.feature.settings.SettingsTags
import com.mapineda48.phonotrainer.shell.ShellTags
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.concurrent.TimeUnit
import javax.inject.Inject
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.Timeout

/**
 * Keyboard, D-pad and switch access (spec A-13; work-plan WP-19, architecture 21.5) on three screens: Home, the Clip
 * page and Settings, with a clip brought through the real stack ([TestSeeder]). Tab, sent as a key event through the
 * instrumentation, walks every control of the destination in reading order (top to bottom, then left to right on a
 * line) and each one shows the focus ring: the semantics say so and a screenshot shows the `focus` colour around it.
 * Shift+Tab goes back one control, and the D-pad moves the focus down the page with the ring on.
 */
@OptIn(ExperimentalTestApi::class)
@HiltAndroidTest
class KeyboardTraversalTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  /** A stuck test gives the one managed device of this computer back (work-plan 1.2). */
  @get:Rule(order = 2)
  val timeout: Timeout = Timeout.builder().withTimeout(LIMIT_S, TimeUnit.SECONDS).withLookingForStuckThread(true).build()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var seeder: TestSeeder

  private val phono = PhonoRobot(compose)
  private val keys = KeyboardRobot(compose)
  private val density = InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density

  @Before
  fun setUp() {
    hilt.inject()
    runBlocking { settings.update { it.copy(welcomeDone = true) } }
  }

  @After
  fun tearDown() {
    if (phono.isLaunched()) phono.scenario.close()
  }

  @Test
  fun homeIsWalkedInReadingOrderWithTheFocusRingOnEachControl() {
    val id = seedAClip()
    phono.launch()
    phono.waitForTag(HomeTags.shelfCard(id))
    phono.waitForTag(HomeTags.TODAY_START)
    val expected = clickableOfThePage(HomeKey) { compose.onNodeWithTag(HomeTags.PAGE).scrollToTop() }
    walk(HomeKey, expected)
  }

  @Test
  fun theClipPageIsWalkedInReadingOrderWithTheFocusRingOnEachControl() {
    val id = seedAClip()
    phono.launch()
    val key = ClipKey(id)
    phono.open(key)
    phono.assertShown(key)
    phono.waitForTag(LibraryTags.tab(ClipTab.SHORTS))
    val expected = clickableOfThePage(key) { compose.onNodeWithTag(LibraryTags.CLIP_LIST).performScrollToIndex(0) }
    walk(key, expected)
  }

  @Test
  fun settingsIsWalkedInReadingOrderWithTheFocusRingOnEachControl() {
    phono.launch()
    phono.open(SettingsKey)
    phono.assertShown(SettingsKey)
    phono.waitForTag(SettingsTags.PAGE)
    val expected = clickableOfThePage(SettingsKey) { compose.onNodeWithTag(SettingsTags.PAGE).performScrollToIndex(0) }
    walk(SettingsKey, expected)
  }

  @Test
  fun shiftTabGoesBackAndTheDPadMovesDownSettingsWithTheRingOn() {
    phono.launch()
    phono.open(SettingsKey)
    phono.assertShown(SettingsKey)
    phono.waitForTag(SettingsTags.PAGE)
    val inside = ShellTags.destination(SettingsKey)

    // Shift+Tab: from the second control of Settings back to its first.
    toFirstControl(inside)
    val first = checkNotNull(keys.focused()) { "Tab left nothing focused" }
    check(keys.isInside(first, inside)) { "Tab never reached Settings: ${keys.nameOf(first)} has the focus" }
    keys.press(KeyEvent.KEYCODE_TAB)
    val second = checkNotNull(keys.focused()) { "Tab left nothing focused" }
    check(keys.isInside(second, inside)) { "Tab left Settings after its first control, for ${keys.nameOf(second)}" }
    assertThat(keys.nameOf(second)).isNotEqualTo(keys.nameOf(first))
    keys.press(KeyEvent.KEYCODE_TAB, shift = true)
    assertWithMessage("Shift+Tab from ${keys.nameOf(second)}").that(keys.focused()?.let(keys::nameOf)).isEqualTo(keys.nameOf(first))

    // The D-pad: each of DPAD_STEPS presses moves the focus down Settings (a long list), and the ring is on and drawn.
    var previous = checkNotNull(keys.focused()) { "Shift+Tab left nothing focused" }
    val stops = mutableListOf(keys.nameOf(previous))
    repeat(DPAD_STEPS) { step ->
      keys.press(KeyEvent.KEYCODE_DPAD_DOWN)
      val next = checkNotNull(keys.focused()) { "D-pad down ${step + 1} left nothing focused after ${stops.joinToString(" → ")}" }
      check(keys.isInside(next, inside)) {
        "D-pad down ${step + 1} left Settings for ${keys.nameOf(next)} after ${stops.joinToString(" → ")}"
      }
      val before = keys.node(previous.id)
      val stop = keys.stop(next)
      assertWithMessage("D-pad down ${step + 1} moves the focus (${stops.joinToString(" → ")})").that(stop.id).isNotEqualTo(previous.id)
      if (before != null) {
        assertWithMessage("${stop.name} lies below ${stops.last()}")
          .that(keys.unclipped(next).top).isAtLeast(keys.unclipped(before).top - TOLERANCE_DP * density)
      }
      assertWithMessage("the focus ring of ${stop.name} is on").that(stop.ringShown).isTrue()
      assertWithMessage("a focus ring is drawn around ${stop.name}").that(stop.ringDrawn).isTrue()
      stops += stop.name
      previous = next
    }
    assertThat(stops).hasSize(DPAD_STEPS + 1)
  }

  /**
   * Puts the focus on the first control of [key]'s destination, then presses Tab until the focus leaves it (the bottom
   * bar) or comes back to an element it reached: every stop shows its ring, follows the previous one in reading order,
   * and together they reach every control of [expected].
   */
  private fun walk(key: NavKey, expected: Set<String>) {
    val inside = ShellTags.destination(key)
    val stops = mutableListOf<KeyboardRobot.Stop>()
    val problems = mutableListOf<String>()
    toFirstControl(inside)
    for (press in 0 until MAX_STOPS) {
      if (press > 0) keys.press(KeyEvent.KEYCODE_TAB)
      val node = keys.focused()
      if (node == null) {
        problems += "Tab $press left nothing focused"
        break
      }
      if (stops.any { it.id == node.id } || !keys.isInside(node, inside)) break
      val stop = keys.stop(node)
      // A control reported to its owner without a ring (KnownDefects) is still walked: order and reach are checked.
      if (!KnownDefects.drawsNoFocusRing(node.config.getOrNull(SemanticsProperties.TestTag))) {
        if (!stop.ringShown) problems += "\"${stop.name}\" has the focus but its focus ring is off"
        if (!stop.ringDrawn) problems += "\"${stop.name}\" has the focus but no focus ring is drawn around it"
      }
      stops.lastOrNull()?.let { previous ->
        val before = keys.node(previous.id)?.let(keys::unclipped)
        if (before != null && !keys.readsAfter(before, stop.bounds, TOLERANCE_DP * density)) {
          problems += "\"${stop.name}\" (at ${stop.bounds}) is reached after \"${previous.name}\" (at $before), against reading order"
        }
      }
      stops += stop
    }
    val reached = stops.map { it.name }.toSet()
    val missed = expected - reached
    if (missed.isNotEmpty()) {
      // What the owner needs to know: whether the control is focusable at all, and whether Shift+Tab reaches it.
      val backwards = backwardReach(inside)
      problems += "never reached by Tab: " + missed.joinToString("; ") { name ->
        "$name (${keys.focusability(name, inside)}; ${if (name in backwards) "Shift+Tab reaches it" else "nor Shift+Tab"})"
      }
    }
    check(problems.isEmpty()) {
      "Keyboard access (A-13) on $key failed:\n" + problems.joinToString("\n") { "- $it" } +
        "\nTab order: ${stops.joinToString(" → ") { it.name }}"
    }
  }

  /**
   * Tab until the focus is inside the destination tagged [inside] (it may start in a banner above it, or nowhere),
   * then Shift+Tab until it leaves the destination's start and Tab once more: the focus is then on its first control,
   * whatever had the focus when the walk began.
   */
  private fun toFirstControl(inside: String) {
    for (press in 1..MAX_STOPS) {
      keys.press(KeyEvent.KEYCODE_TAB)
      if (keys.focused()?.let { keys.isInside(it, inside) } == true) break
    }
    for (press in 1..MAX_STOPS) {
      val before = keys.focused() ?: return
      keys.press(KeyEvent.KEYCODE_TAB, shift = true)
      val now = keys.focused()
      if (now == null || !keys.isInside(now, inside)) {
        keys.press(KeyEvent.KEYCODE_TAB)
        return
      }
      if (now.id == before.id) return
    }
  }

  /** The names Shift+Tab reaches inside the destination tagged [inside], from where the forward walk left the focus. */
  private fun backwardReach(inside: String): Set<String> {
    val names = linkedSetOf<String>()
    var entered = false
    for (press in 1..MAX_STOPS) {
      keys.press(KeyEvent.KEYCODE_TAB, shift = true)
      val node = keys.focused() ?: break
      if (keys.isInside(node, inside)) {
        entered = true
        if (!names.add(keys.nameOf(node))) break
      } else if (entered) {
        break
      }
    }
    return names
  }

  /**
   * The enabled clickable controls of [key]'s destination, gathered while its page is scrolled from top to bottom and,
   * at each step, each row that scrolls sideways (a shelf) from its start to its end and back; then [toTop] puts the
   * page back.
   */
  private fun clickableOfThePage(key: NavKey, toTop: () -> Unit): Set<String> {
    val inside = ShellTags.destination(key)
    val found = linkedSetOf<String>()
    fun gather() {
      found += keys.clickableInside(inside)
      walkShelves(inside) { found += keys.clickableInside(inside) }
    }
    gather()
    val list = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange))
      .fetchSemanticsNodes().firstOrNull { keys.isInside(it, inside) }
    if (list != null) {
      val page = compose.onNode(SemanticsMatcher("the page") { it.id == list.id })
      for (step in 0 until MAX_PAGES) {
        val node = page.fetchSemanticsNode()
        val range = node.config[SemanticsProperties.VerticalScrollAxisRange]
        if (range.value() >= range.maxValue()) break
        page.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, node.boundsInRoot.height * PAGE_STEP) }
        compose.waitForIdle()
        gather()
      }
    }
    toTop()
    compose.waitForIdle()
    return found
  }

  /**
   * Scrolls each row inside the destination tagged [inside] that scrolls sideways (a shelf of clip cards) from its
   * start to its end, calling [each] at every step, then back to its start: what lies past its edge is a control too.
   */
  private fun walkShelves(inside: String, each: () -> Unit) {
    val shelves = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.HorizontalScrollAxisRange))
      .fetchSemanticsNodes().filter { keys.isInside(it, inside) && SemanticsActions.ScrollBy in it.config }
    shelves.forEach { shelf ->
      val row = compose.onNode(SemanticsMatcher("the shelf ${shelf.id}") { it.id == shelf.id })
      fun now(): SemanticsNode? = runCatching { row.fetchSemanticsNode() }.getOrNull()
      for (step in 0 until MAX_PAGES) {
        val node = now() ?: return@forEach
        val range = node.config[SemanticsProperties.HorizontalScrollAxisRange]
        if (range.value() >= range.maxValue()) break
        row.performSemanticsAction(SemanticsActions.ScrollBy) { it(node.boundsInRoot.width * PAGE_STEP, 0f) }
        compose.waitForIdle()
        each()
      }
      val node = now() ?: return@forEach
      if (SemanticsActions.ScrollToIndex in node.config) {
        row.performSemanticsAction(SemanticsActions.ScrollToIndex) { it(0) }
      } else {
        row.performSemanticsAction(SemanticsActions.ScrollBy) {
          it(-node.config[SemanticsProperties.HorizontalScrollAxisRange].value(), 0f)
        }
      }
      compose.waitForIdle()
    }
  }

  /** Scrolls a `verticalScroll` page (Home) back to its top. */
  private fun SemanticsNodeInteraction.scrollToTop() {
    val range = fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
    performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, -range.value()) }
  }

  /** A short clip (twelve phrases) brought to the phone through the real stack: a few shorts on its page. */
  private fun seedAClip() = runBlocking {
    seeder.computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
    seeder.seedLibrary("Ordering coffee", video = false).single()
  }

  private companion object {
    const val LIMIT_S = 240L
    const val WORDS = 60
    const val PHRASES = 12
    const val MAX_STOPS = 150
    const val MAX_PAGES = 30
    const val PAGE_STEP = 0.6f
    const val DPAD_STEPS = 5
    const val TOLERANCE_DP = 4f
  }
}
