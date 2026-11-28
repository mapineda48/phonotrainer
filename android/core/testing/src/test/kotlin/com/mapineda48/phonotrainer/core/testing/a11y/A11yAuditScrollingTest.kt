package com.mapineda48.phonotrainer.core.testing.a11y

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.VerticalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.google.common.truth.Truth.assertThat
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * The scrolling audit (`A11yAudit.scrollingProblems`, work-plan WP-19 SC-12): it reaches what a lazy list composes only
 * when scrolled to, and the cards of a row that comes into view inside it; it measures a node a scroll container hides
 * once it is in view (a node it only cuts keeps its whole touch bounds) and reports one no step shows, a pager's other
 * pages excepted; it never moves a pager, puts each list back at its start, says when its limits cut it short, and with
 * roles on refuses a clickable node that says nothing of what it is.
 */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w360dp-h640dp")
class A11yAuditScrollingTest {
  @get:Rule
  val compose = createComposeRule()

  private lateinit var density: Density

  private fun problems(roles: Boolean = false) = A11yAudit.scrollingProblems(compose, density, roles)

  @Test
  fun aRowALazyListComposesOnlyWhenScrolledToIsAudited() {
    lateinit var list: LazyListState
    compose.setContent {
      density = LocalDensity.current
      list = rememberLazyListState()
      LazyColumn(Modifier.fillMaxSize(), state = list) {
        items(ROWS) { index ->
          val row = Modifier.fillMaxWidth().height(56.dp)
          if (index == UNLABELLED_ROW) {
            Box(row.clickable(role = Role.Button) {})
          } else {
            Box(row.clickable(role = Role.Button) {}) { Text("Row $index") }
          }
        }
      }
    }
    // What is composed at first is clean: the unlabelled row is far below.
    A11yAudit.assertClean(compose, density)

    val found = problems()
    assertThat(found).hasSize(1)
    assertThat(found.single()).contains("has no label")
    // The walk puts the list back at its start.
    compose.runOnIdle { assertThat(list.firstVisibleItemIndex).isEqualTo(0) }
  }

  @Test
  fun aTargetTheScrollContainerHidesIsMeasuredOnceItIsInView() {
    compose.setContent {
      density = LocalDensity.current
      Box(Modifier.size(360.dp, 300.dp)) {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
          Box(Modifier.fillMaxWidth().height(400.dp))
          // Composed below the fold: its touch bounds are empty until the column scrolls it into view.
          Box(Modifier.size(48.dp).clickable(role = Role.Button) {}.semantics { contentDescription = "Play" })
          Box(Modifier.fillMaxWidth().height(400.dp))
        }
      }
    }
    assertThat(runCatching { A11yAudit.assertClean(compose, density) }.exceptionOrNull())
      .hasMessageThat().contains("\"Play\" is 0 × 0 dp")
    assertThat(problems()).isEmpty()
  }

  @Test
  fun aTargetTheScrollContainerCutsKeepsItsWholeTouchBounds() {
    compose.setContent {
      density = LocalDensity.current
      Box(Modifier.size(360.dp, 300.dp)) {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
          Box(Modifier.fillMaxWidth().height(276.dp))
          // 24 dp of it show at the bottom edge until the column scrolls.
          Box(Modifier.size(48.dp).clickable(role = Role.Button) {}.semantics { contentDescription = "Play" })
          Box(Modifier.fillMaxWidth().height(400.dp))
        }
      }
    }
    A11yAudit.assertClean(compose, density)
    assertThat(problems()).isEmpty()
  }

  @Test
  fun aTargetTooSmallWhereverItIsShownIsReported() {
    compose.setContent {
      density = LocalDensity.current
      Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Box(Modifier.fillMaxWidth().height(900.dp))
        // A merging parent that takes its child's click gets no minimum touch size (a clickable of its own would).
        Column(Modifier.semantics(mergeDescendants = true) {}) {
          Box(Modifier.size(24.dp).semantics { contentDescription = "Close"; onClick { true } })
        }
      }
    }
    val found = problems()
    assertThat(found).hasSize(1)
    assertThat(found.single()).contains("\"Close\" is 24 × 24 dp, under 48 × 48 dp")
  }

  @Test
  fun aControlLaidOutWithNoSizeIsReportedWhereverTheWalkGoes() {
    compose.setContent {
      density = LocalDensity.current
      Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        Box(Modifier.size(56.dp).clickable(role = Role.Button) {}) { Text("Start") }
        // A chip squeezed to nothing by its parent: in the semantics tree, drawn nowhere.
        Box(Modifier.size(0.dp).clickable(role = Role.Button) {}.semantics { contentDescription = "Elided word" })
        Box(Modifier.fillMaxWidth().height(900.dp))
      }
    }
    val found = problems()
    assertThat(found).hasSize(1)
    assertThat(found.single()).isEqualTo("\"Elided word\" is laid out at 0 × 0 dp: nothing draws it")
  }

  @Test
  fun aRowThatComesIntoViewInsideTheListIsWalkedToo() {
    compose.setContent {
      density = LocalDensity.current
      LazyColumn(Modifier.fillMaxSize()) {
        items(ROWS) { index ->
          if (index == SHELF_ROW) {
            LazyRow(Modifier.fillMaxWidth().height(56.dp)) {
              items(ROWS) { card ->
                val box = Modifier.size(80.dp, 56.dp).clickable(role = Role.Button) {}
                if (card == UNLABELLED_ROW) Box(box) else Box(box) { Text("Card $card") }
              }
            }
          } else {
            Box(Modifier.fillMaxWidth().height(56.dp).clickable(role = Role.Button) {}) { Text("Row $index") }
          }
        }
      }
    }
    val found = problems()
    assertThat(found).hasSize(1)
    assertThat(found.single()).contains("has no label")
  }

  @Test
  fun aControlWhatHoldsItHidesWhereverTheWalkGoesIsReported() {
    compose.setContent {
      density = LocalDensity.current
      Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        // A card that clips its content at a height too small for it: its second line has a size and is drawn nowhere.
        Box(Modifier.fillMaxWidth().height(48.dp).clipToBounds()) {
          Box(Modifier.size(96.dp, 48.dp).clickable(role = Role.Button) {}) { Text("Linking") }
          Box(Modifier.offset(y = 48.dp).size(96.dp, 48.dp).clickable(role = Role.Button) {}) { Text("Elided word") }
        }
        Box(Modifier.fillMaxWidth().height(900.dp))
      }
    }
    // The screen tests' audit measures touch bounds, which the clip does not cut: it sees a whole target.
    A11yAudit.assertClean(compose, density)
    val found = problems()
    assertThat(found).containsExactly("\"Elided word\" is never on screen: what holds it hides it wherever the walk scrolls")
  }

  @Test
  fun aControlOnAPagersOtherPageIsNotReportedAsHidden() {
    compose.setContent {
      density = LocalDensity.current
      val pager = rememberPagerState { PAGES }
      VerticalPager(pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1) { page ->
        Box(Modifier.fillMaxSize()) {
          Box(Modifier.size(56.dp).clickable(role = Role.Button) {}) { Text("Page $page") }
        }
      }
    }
    // The next page is composed, out of view.
    val next = compose.onNode(hasText("Page 1")).fetchSemanticsNode()
    assertThat(next.boundsInRoot.isEmpty).isTrue()
    assertThat(problems()).isEmpty()
  }

  @Test
  fun walkingAScrollerOnAPagersPageNeverTurnsThePage() {
    lateinit var pager: PagerState
    compose.setContent {
      density = LocalDensity.current
      pager = rememberPagerState { PAGES }
      VerticalPager(pager, Modifier.fillMaxSize()) { page ->
        // The card's captions: a short scroller with more words than it shows.
        Column(Modifier.fillMaxWidth().height(200.dp).verticalScroll(rememberScrollState())) {
          repeat(ROWS / 4) { row ->
            Box(Modifier.fillMaxWidth().height(56.dp).clickable(role = Role.Button) {}) { Text("Page $page, word $row") }
          }
        }
      }
    }
    assertThat(problems()).isEmpty()
    compose.runOnIdle {
      assertThat(pager.currentPage).isEqualTo(0)
      assertThat(pager.currentPageOffsetFraction).isEqualTo(0f)
    }
  }

  @Test
  fun aWalkItsStepLimitCutsShortSaysSo() {
    compose.setContent {
      density = LocalDensity.current
      LazyColumn(Modifier.fillMaxSize()) {
        items(LONG_LIST) { index ->
          Box(Modifier.fillMaxWidth().height(56.dp).clickable(role = Role.Button) {}) { Text("Row $index") }
        }
      }
    }
    val found = problems()
    assertThat(found).hasSize(1)
    assertThat(found.single()).contains("stopped after ${A11yAudit.MAX_STEPS} steps, before its end")
  }

  @Test
  fun aWalkItsContainerLimitCutsShortSaysSo() {
    compose.setContent {
      density = LocalDensity.current
      Column(Modifier.fillMaxSize()) {
        repeat(A11yAudit.MAX_SCROLLERS + 1) {
          Row(Modifier.fillMaxWidth().height(10.dp).horizontalScroll(rememberScrollState())) {
            Box(Modifier.size(720.dp, 10.dp))
          }
        }
      }
    }
    val found = problems()
    assertThat(found).hasSize(1)
    assertThat(found.single()).contains("the walk stopped after ${A11yAudit.MAX_SCROLLERS} scroll containers")
  }

  @Test
  fun aPagerIsNeverMoved() {
    lateinit var pager: PagerState
    compose.setContent {
      density = LocalDensity.current
      pager = rememberPagerState { PAGES }
      VerticalPager(pager, Modifier.fillMaxSize()) { page ->
        Box(Modifier.fillMaxSize()) {
          Box(Modifier.size(56.dp).clickable(role = Role.Button) {}) { Text("Page $page") }
        }
      }
    }
    assertThat(problems()).isEmpty()
    compose.runOnIdle { assertThat(pager.currentPage).isEqualTo(0) }
  }

  @Test
  fun withRolesAClickableNodeThatSaysNothingOfWhatItIsIsReported() {
    compose.setContent {
      density = LocalDensity.current
      Column {
        Box(Modifier.size(56.dp).clickable(role = Role.Button) {}) { Text("Start") }
        // The label of its click says what it does ("double-tap to pause").
        Box(Modifier.size(56.dp).clickable(onClickLabel = "Pause") {}) { Text("Short 1 of 3") }
        Box(Modifier.size(56.dp).clickable {}) { Text("Somewhere") }
      }
    }
    assertThat(problems(roles = false)).isEmpty()
    val found = problems(roles = true)
    assertThat(found).hasSize(1)
    assertThat(found.single()).isEqualTo("\"Somewhere\" has no role")
  }

  @Test
  fun aNodeThatNeedsNoRoleKeepsItsOtherChecks() {
    compose.setContent {
      density = LocalDensity.current
      Column {
        Box(Modifier.size(56.dp).clickable {}) { Text("Close sheet") }
        Box(Modifier.size(56.dp).clickable {})
      }
    }
    val found = A11yAudit.scrollingProblems(compose, density, roles = true, noRoleNeeded = { true })
    assertThat(found).hasSize(1)
    assertThat(found.single()).contains("has no label")
  }

  @Test
  fun aSkippedNodeIsLeftOut() {
    compose.setContent {
      density = LocalDensity.current
      Box(Modifier.size(56.dp).clickable {})
    }
    assertThat(problems()).hasSize(1)
    assertThat(A11yAudit.scrollingProblems(compose, density, skip = { true })).isEmpty()
  }

  private companion object {
    const val ROWS = 60
    const val UNLABELLED_ROW = 50
    const val SHELF_ROW = 40
    const val PAGES = 3

    /** Far more rows than the walk's steps reach: 56 dp rows, 60 steps of 60 % of a 640 dp viewport. */
    const val LONG_LIST = 2_000
  }
}
