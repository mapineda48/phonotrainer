package com.mapineda48.phonotrainer.e2e.flows

import android.content.Context
import android.os.SystemClock
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.platform.app.InstrumentationRegistry
import com.mapineda48.phonotrainer.core.domain.api.ClipRepository
import com.mapineda48.phonotrainer.core.domain.api.ComputerStatusRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.api.SyncController
import com.mapineda48.phonotrainer.core.domain.model.ClipDetail
import com.mapineda48.phonotrainer.core.domain.model.HostPort
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.di.NetworkLedger
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import dagger.hilt.android.testing.HiltAndroidRule
import java.util.concurrent.TimeUnit
import javax.inject.Inject
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Rule
import org.junit.rules.Timeout

/**
 * What every cross-area flow shares (work-plan WP-19 "Closing integration"; architecture 21.5): the global test set
 * with every repository real, the Compose rule over every activity of the app's process, the façade robot, this test's
 * fake computer and [TestSeeder], and a time limit that gives the one managed device of this computer back if a flow
 * hangs. Each flow ends with spec X-AC1's check, [assertOnlyTheComputerWasContacted].
 *
 * The learner's actions of a flow that SC-13 covers are TalkBack's ([activate]: the node's click action, never a
 * touch); the other flows tap as the area robots do.
 */
@OptIn(ExperimentalTestApi::class)
abstract class FlowTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  @get:Rule(order = 2)
  val timeout: Timeout = Timeout.builder().withTimeout(LIMIT_S, TimeUnit.SECONDS).withLookingForStuckThread(true).build()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var seeder: TestSeeder

  @Inject lateinit var computer: FakeComputer

  @Inject lateinit var ledger: NetworkLedger

  @Inject lateinit var clips: ClipRepository

  @Inject lateinit var sync: SyncController

  @Inject lateinit var status: ComputerStatusRepository

  protected val phono = PhonoRobot(compose)

  protected val app: Context = InstrumentationRegistry.getInstrumentation().targetContext

  @After
  fun closeTheApp() {
    if (phono.isLaunched()) phono.scenario.close()
  }

  /** Injects this test, sets whether the Welcome is done, runs [before] and launches the app. */
  protected fun start(welcomeDone: Boolean = true, before: suspend () -> Unit = {}) {
    hilt.inject()
    runBlocking {
      settings.update { it.copy(welcomeDone = welcomeDone) }
      before()
    }
    phono.launch()
  }

  /** The words of one of the app's string resources (nodes are found by resource, never by literal text). */
  protected fun words(id: Int, vararg args: Any): String = app.getString(id, *args)

  protected fun plural(id: Int, count: Int, vararg args: Any): String = app.resources.getQuantityString(id, count, *args)

  /** The clip [id] as the real repository has it now, or null once it left this phone. */
  protected fun detail(id: JobId): ClipDetail? = runBlocking { clips.clip(id).first() }

  /**
   * Waits until [done], at most [timeoutMs], asking for a sync pass and releasing the work the stack scheduled about
   * every half second meanwhile (the periodic sync stays waiting, `WorkDriver.runEnqueued`); [what] names the wait in
   * its failure.
   */
  protected fun driveUntil(what: String, timeoutMs: Long = DRIVE_TIMEOUT_MS, syncPass: Boolean = true, done: () -> Boolean) {
    var drivenAt = 0L
    try {
      compose.waitUntil(timeoutMs) {
        val now = SystemClock.uptimeMillis()
        if (now - drivenAt >= DRIVE_EVERY_MS) {
          drivenAt = now
          if (syncPass) sync.syncNow(SyncReason.SYNC_NOW)
          seeder.workDriver.runEnqueued(periodic = false)
        }
        done()
      }
    } catch (timedOut: ComposeTimeoutException) {
      throw AssertionError("$what did not happen within $timeoutMs ms; the sync state is ${sync.state.value}", timedOut)
    }
  }

  /**
   * TalkBack's double tap on the node matching [matcher] (SC-13's automated equivalent): in a lazy [list] it is first
   * composed with the list's scroll action, then brought on screen with its scrolling parent's scroll action when it
   * has one, and then its click action runs; no touch reaches the screen.
   */
  protected fun activate(matcher: SemanticsMatcher, useUnmergedTree: Boolean = false, list: String? = null) {
    if (list != null) {
      compose.waitUntilAtLeastOneExists(hasTestTag(list), PhonoRobot.TIMEOUT_MS)
      compose.onNodeWithTag(list).performScrollToNode(matcher)
    }
    compose.waitUntilAtLeastOneExists(matcher, PhonoRobot.TIMEOUT_MS)
    val node = compose.onNode(matcher, useUnmergedTree)
    if (compose.onAllNodes(matcher and hasAnyAncestor(hasScrollAction()), useUnmergedTree).fetchSemanticsNodes().isNotEmpty()) {
      node.performScrollTo()
    }
    node.performSemanticsAction(SemanticsActions.OnClick)
    compose.waitForIdle()
  }

  protected fun activate(tag: String, useUnmergedTree: Boolean = false, list: String? = null) =
    activate(hasTestTag(tag), useUnmergedTree, list)

  /**
   * Spec X-AC1, first half: every connection the app opened in this flow went to this test's computer (or, unsigned and
   * only to say hello, to one of [checked]), and the ledger heard every request the computer received.
   */
  protected fun assertOnlyTheComputerWasContacted(checked: Collection<HostPort> = emptyList()) =
    ledger.assertOnlyContacted(computer, checked)

  protected companion object {
    /** No flow needs more; a stuck one gives the managed device back. */
    const val LIMIT_S = 240L
    const val DRIVE_TIMEOUT_MS = 30_000L
    const val DRIVE_EVERY_MS = 500L
  }
}
