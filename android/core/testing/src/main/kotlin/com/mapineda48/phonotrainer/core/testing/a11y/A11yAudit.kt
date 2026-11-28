package com.mapineda48.phonotrainer.core.testing.a11y

import androidx.compose.ui.semantics.ScrollAxisRange
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.SemanticsPropertyKey
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.SemanticsNodeInteractionsProvider
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.Density

/**
 * The automated accessibility audit of architecture 18 (SC-12): every clickable node in the merged semantics tree
 * has an accessible label (text or content description) and touch bounds of at least 48 × 48 dp. Every screen test
 * calls it after setting its content.
 *
 * [assertClean] looks at what is composed, where it is. [assertCleanScrolling] is the same rule for a screen that
 * scrolls, on a device or in a screen test: it walks each scroll container from its start to its end, so the rows a
 * lazy list composes only when they come into view are audited too, and a node a scroll container hides entirely
 * (whose touch bounds are then empty) is measured only once the walk brings it into view, and reported when no step
 * ever does; with `roles` on, a clickable node must also say what it is (A-04: a role, an editable text field, or the
 * label of its click). A walk its limits cut short says so. The WP-19 sweep runs it on every destination of the app
 * (work-plan WP-19, SC-12).
 */
object A11yAudit {
  private const val MIN_TOUCH_DP = 48f

  /** How far a step of the walk moves a scroll container, as a share of its viewport: steps overlap. */
  private const val STEP = 0.6f

  /**
   * At most this many steps per scroll container (a guard against a container that never reports its end); a walk cut
   * short by it is a problem, since what lies beyond is not audited.
   */
  internal const val MAX_STEPS = 60

  /**
   * At most this many scroll containers per walk, nested ones included (rows of a list come back with new ids); a walk
   * that meets more is a problem, since the rest are not audited.
   */
  internal const val MAX_SCROLLERS = 40

  fun assertClean(rule: SemanticsNodeInteractionsProvider, density: Density) {
    val problems = rule.onAllNodes(hasClickAction(), useUnmergedTree = false).fetchSemanticsNodes()
      .mapNotNull { node -> problemOf(node, density) }
    check(problems.isEmpty()) { "Accessibility audit failed:\n" + problems.joinToString("\n") { "- $it" } }
  }

  /**
   * [assertClean] for a screen that scrolls: see [scrollingProblems]. A pager is never moved (its other pages are other
   * content, audited when they show); nodes [skip] accepts are left out.
   */
  fun assertCleanScrolling(
    rule: SemanticsNodeInteractionsProvider,
    density: Density,
    roles: Boolean = false,
    skip: (SemanticsNode) -> Boolean = { false },
    noRoleNeeded: (SemanticsNode) -> Boolean = { false },
  ) {
    val problems = scrollingProblems(rule, density, roles, skip, noRoleNeeded)
    check(problems.isEmpty()) { "Accessibility audit failed:\n" + problems.joinToString("\n") { "- $it" } }
  }

  /**
   * Every problem of the screen on display, each scroll container (a pager excepted) walked from its start to its end
   * and put back at its start, a container that comes into view during the walk (a row inside a list) walked when it
   * shows: clickable nodes without a label; touch bounds under 48 × 48 dp (a node is measured where the walk shows at
   * least part of it; one laid out with no size is drawn nowhere and always reported); clickable nodes that no step of
   * the walk shows on screen (what holds them hides them wherever it scrolls, as a card that clips its last line does),
   * those on a pager's other pages excepted; with [roles], clickable nodes that say neither their role, nor that they
   * are an editable field, nor what their click does (its label), those [noRoleNeeded] accepts excepted (a library's
   * own controls); and a walk cut short by [MAX_STEPS] or [MAX_SCROLLERS]. Each problem is listed once, however many
   * steps meet it.
   */
  fun scrollingProblems(
    rule: SemanticsNodeInteractionsProvider,
    density: Density,
    roles: Boolean = false,
    skip: (SemanticsNode) -> Boolean = { false },
    noRoleNeeded: (SemanticsNode) -> Boolean = { false },
  ): List<String> {
    val walk = Walk(rule, density, roles, skip, noRoleNeeded)
    walk.pass()
    walk.walkNewScrollers()
    return walk.problems()
  }

  private fun problemOf(node: SemanticsNode, density: Density): String? {
    val label = labelOf(node)
    val bounds = node.touchBoundsInRoot
    return when {
      label.isNullOrBlank() -> "clickable node ${node.id} has no label"
      else -> sizeProblem(label, bounds.width, bounds.height, density)
    }
  }

  /** "\"Play\" is 40 × 40 dp, under 48 × 48 dp", or null when [widthPx] × [heightPx] is a whole target. */
  private fun sizeProblem(label: String, widthPx: Float, heightPx: Float, density: Density): String? {
    val minPx = MIN_TOUCH_DP * density.density
    // A small tolerance for sub-pixel rounding of the 48 dp minimum.
    if (widthPx >= minPx - 1f && heightPx >= minPx - 1f) return null
    val w = widthPx / density.density
    val h = heightPx / density.density
    return "\"$label\" is ${"%.0f".format(w)} × ${"%.0f".format(h)} dp, under 48 × 48 dp"
  }

  private fun labelOf(node: SemanticsNode): String? {
    val config = node.config
    val described = config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
    val text = config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
    return listOfNotNull(described, text).firstOrNull { it.isNotBlank() }
  }

  /** One walk of [scrollingProblems]: what it found so far, by node (its tag and label, stable across steps). */
  private class Walk(
    private val rule: SemanticsNodeInteractionsProvider,
    private val density: Density,
    private val roles: Boolean,
    private val skip: (SemanticsNode) -> Boolean,
    private val noRoleNeeded: (SemanticsNode) -> Boolean,
  ) {
    private val unlabelled = LinkedHashMap<String, String>()
    private val roleless = LinkedHashMap<String, String>()
    private val small = LinkedHashMap<String, String>()

    /** Nodes some step measured as whole targets. */
    private val whole = HashSet<String>()

    /** Nodes some step showed on screen, at least in part. */
    private val seen = HashSet<String>()

    /** Nodes a step met hidden (empty bounds), with how a problem names them: a problem unless a later step shows them. */
    private val hidden = LinkedHashMap<String, String>()

    /** Where the walk's limits cut it short. */
    private val cut = LinkedHashMap<String, String>()

    /** The scroll containers walked or being walked, by semantics id. */
    private val walked = HashSet<Int>()

    fun problems(): List<String> =
      unlabelled.values + roleless.values + small.filterKeys { it !in whole }.values +
        hidden.filterKeys { it !in seen }.values + cut.values

    /** Audits every clickable node composed now. */
    fun pass() {
      rule.onAllNodes(hasClickAction()).fetchSemanticsNodes(atLeastOneRootRequired = false)
        .filterNot(skip)
        .forEach(::look)
    }

    private fun look(node: SemanticsNode) {
      val label = labelOf(node)
      val key = keyOf(node, label)
      if (label.isNullOrBlank()) {
        unlabelled[key] = "clickable node ${describe(node)} has no label"
        return
      }
      if (roles && !saysWhatItIs(node) && !noRoleNeeded(node)) roleless[key] = "\"$label\"${tagOf(node)?.let { " ($it)" }.orEmpty()} has no role"
      if (key in whole) return
      // A control laid out with no size is drawn nowhere: nobody can see it, touch it, or reach it with TalkBack or a
      // keyboard, wherever the walk scrolls.
      if (node.size.width == 0 || node.size.height == 0) {
        small[key] = "\"$label\"${tagOf(node)?.let { " ($it)" }.orEmpty()} is laid out at " +
          "${"%.0f".format(node.size.width / density.density)} × ${"%.0f".format(node.size.height / density.density)} dp: " +
          "nothing draws it"
        return
      }
      // A node its scroll container hides entirely has empty bounds; it is measured when it shows, and reported if no
      // step ever shows it (a pager's other pages excepted: the walk never turns a page). A node that shows in part
      // keeps its whole touch bounds.
      val touch = node.touchBoundsInRoot
      if (node.boundsInRoot.isEmpty || touch.isEmpty) {
        if (!onAnotherPage(node)) {
          hidden.putIfAbsent(
            key,
            "\"$label\"${tagOf(node)?.let { " ($it)" }.orEmpty()} is never on screen: what holds it hides it " +
              "wherever the walk scrolls",
          )
        }
        return
      }
      seen += key
      val problem = sizeProblem(label, touch.width, touch.height, density)
      if (problem == null) whole += key else small[key] = problem
    }

    /** Walks every scroll container on display that is not walked yet ([MAX_SCROLLERS] at most, or a problem). */
    fun walkNewScrollers() {
      while (true) {
        val next = scrollers().firstOrNull { it.id !in walked } ?: return
        if (walked.size >= MAX_SCROLLERS) {
          cut.putIfAbsent(
            SCROLLER_LIMIT,
            "the walk stopped after $MAX_SCROLLERS scroll containers: ${next.name} and any after it are not audited",
          )
          return
        }
        walked += next.id
        next.axes.forEach { walk(next, it) }
      }
    }

    /** The scroll containers on display that the walk moves: everything that scrolls by an offset, but a pager. */
    private fun scrollers(): List<Scroller> =
      rule.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.ScrollBy))
        .fetchSemanticsNodes(atLeastOneRootRequired = false)
        .filterNot { isPager(it) || skip(it) }
        .map { node ->
          Scroller(
            node.id,
            tagOf(node)?.let { "scroll container $it" } ?: "the untagged scroll container ${describe(node)}",
            listOfNotNull(
              SemanticsProperties.VerticalScrollAxisRange.takeIf { it in node.config },
              SemanticsProperties.HorizontalScrollAxisRange.takeIf { it in node.config },
            ),
          )
        }
        .filter { it.axes.isNotEmpty() }

    /**
     * Moves [scroller] along [axis] from its start to its end, auditing at each step (and walking each container that
     * comes into view), then puts it back at its start. [MAX_STEPS] steps that end before the container's end are a
     * problem.
     */
    private fun walk(scroller: Scroller, axis: SemanticsPropertyKey<ScrollAxisRange>) {
      val vertical = axis == SemanticsProperties.VerticalScrollAxisRange
      val container = rule.onNode(SemanticsMatcher("the scroll container ${scroller.id}") { it.id == scroller.id })
      fun current(): SemanticsNode? = runCatching { container.fetchSemanticsNode() }.getOrNull()
      fun value(): Float? = current()?.config?.getOrNull(axis)?.value()
      toStart(container, axis, vertical, ::current)
      pass()
      walkNewScrollers()
      var ended = false
      for (step in 0 until MAX_STEPS) {
        val node = current() ?: return
        val range = node.config.getOrNull(axis) ?: return
        val before = range.value()
        if (before >= range.maxValue()) {
          ended = true
          break
        }
        val viewport = if (vertical) node.boundsInRoot.height else node.boundsInRoot.width
        val step = (viewport * STEP).coerceAtLeast(1f)
        // A container that is not lazy gives its range in pixels: the walk stops at its end, so no scroll is left over
        // for the container around it (nested scrolling would turn the page of a pager that holds it).
        val delta = if (SemanticsActions.ScrollToIndex in node.config) step else minOf(step, range.maxValue() - before)
        container.performSemanticsAction(SemanticsActions.ScrollBy) { scroll ->
          if (vertical) scroll(0f, delta) else scroll(delta, 0f)
        }
        pass()
        walkNewScrollers()
        // A container that no longer moves is at its end, whatever its range says.
        if (value() == before) {
          ended = true
          break
        }
      }
      if (!ended && current()?.config?.getOrNull(axis)?.let { it.value() < it.maxValue() } == true) {
        cut.putIfAbsent(
          "steps of ${scroller.name}",
          "the walk of ${scroller.name} stopped after $MAX_STEPS steps, before its end: what lies beyond is not audited",
        )
      }
      toStart(container, axis, vertical, ::current)
    }

    private fun toStart(
      container: SemanticsNodeInteraction,
      axis: SemanticsPropertyKey<ScrollAxisRange>,
      vertical: Boolean,
      current: () -> SemanticsNode?,
    ) {
      val node = current() ?: return
      if (SemanticsActions.ScrollToIndex in node.config) {
        container.performSemanticsAction(SemanticsActions.ScrollToIndex) { it(0) }
      }
      repeat(MAX_STEPS) {
        val now = current() ?: return
        val value = now.config.getOrNull(axis)?.value() ?: return
        if (value <= 0f) return
        val viewport = if (vertical) now.boundsInRoot.height else now.boundsInRoot.width
        val back = -minOf(value, viewport.coerceAtLeast(1f))
        container.performSemanticsAction(SemanticsActions.ScrollBy) { scroll ->
          if (vertical) scroll(0f, back) else scroll(back, 0f)
        }
        if (current()?.config?.getOrNull(axis)?.value() == value) return
      }
    }

    private fun keyOf(node: SemanticsNode, label: String?): String =
      listOfNotNull(tagOf(node), label?.takeIf { it.isNotBlank() }).joinToString(" | ").ifEmpty { describe(node) }

    private fun describe(node: SemanticsNode): String {
      val role = node.config.getOrNull(SemanticsProperties.Role)?.toString() ?: "no role"
      val where = tagOf(node)?.let { "tagged $it" } ?: ancestorTag(node)?.let { "inside $it" } ?: "under the root"
      val size = node.size
      return "($where, $role, ${"%.0f".format(size.width / density.density)} × " +
        "${"%.0f".format(size.height / density.density)} dp)"
    }
  }

  /** A scroll container of a [Walk], how a problem names it, and the axes it scrolls along. */
  private class Scroller(val id: Int, val name: String, val axes: List<SemanticsPropertyKey<ScrollAxisRange>>)

  /** The key of the [MAX_SCROLLERS] problem (one per walk). */
  private const val SCROLLER_LIMIT = "scrollers"

  /** A pager moves by pages, and each page is its own content: the walk never moves one. */
  private fun isPager(node: SemanticsNode): Boolean = listOf(
    SemanticsActions.PageUp,
    SemanticsActions.PageDown,
    SemanticsActions.PageLeft,
    SemanticsActions.PageRight,
  ).any { it in node.config }

  /**
   * Whether [node] lies on a page of a pager that is not on screen: the part of the page that holds it, a child of the
   * pager, is hidden entirely (a pager keeps neighbouring pages composed, out of view).
   */
  private fun onAnotherPage(node: SemanticsNode): Boolean {
    var child = node
    var parent = node.parent
    while (parent != null) {
      if (isPager(parent)) return child.boundsInRoot.isEmpty
      child = parent
      parent = parent.parent
    }
    return false
  }

  /**
   * A clickable node says what it is with its role (button, switch, tab…), by being an editable text field, or by the
   * label of its click ("double-tap to pause", the short's one node of A-04).
   */
  private fun saysWhatItIs(node: SemanticsNode): Boolean =
    SemanticsProperties.Role in node.config ||
      SemanticsActions.SetText in node.config ||
      !node.config.getOrNull(SemanticsActions.OnClick)?.label.isNullOrBlank()

  private fun tagOf(node: SemanticsNode): String? = node.config.getOrNull(SemanticsProperties.TestTag)

  private fun ancestorTag(node: SemanticsNode): String? {
    var parent = node.parent
    while (parent != null) {
      parent.config.getOrNull(SemanticsProperties.TestTag)?.let { return it }
      parent = parent.parent
    }
    return null
  }
}
