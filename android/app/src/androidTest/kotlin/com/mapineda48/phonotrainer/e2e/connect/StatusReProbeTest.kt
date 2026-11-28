package com.mapineda48.phonotrainer.e2e.connect

import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.api.Clock
import com.mapineda48.phonotrainer.core.domain.api.ComputerStatusRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.testing.computer.Reachability
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.component.ConnectionTags
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.TimeUnit
import javax.inject.Inject
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.Timeout

/**
 * The 5 s re-probe on the end-to-end clock (spec 7.5 "a second failure → not reachable", SC-10): the end-to-end set's
 * `TestClock` moves only when a test moves it, and the probe machine's deadlines are elapsed time, so a computer that
 * stops answering reads "Checking" after the first failed probe and "not reachable" once the re-probe 5 s later fails
 * too, with the test clock where it was. This is the regression test of FOLLOWUP-CONN-TOOLING's fix: before it, the
 * machine compared its deadline with that clock, and the status stayed "Checking" for ever.
 *
 * The library is seeded first and the app stays closed until the end, so no sync pass probes again: only the probe
 * machine's own timer can (a pass of the open app would call `checkNow` and hide the defect).
 */
@HiltAndroidTest
class StatusReProbeTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  /** A stuck test gives the one managed device of this computer back (work-plan 1.2). */
  @get:Rule(order = 2)
  val timeout: Timeout =
    Timeout.builder().withTimeout(LIMIT_S, TimeUnit.SECONDS).withLookingForStuckThread(true).build()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var seeder: TestSeeder

  @Inject lateinit var status: ComputerStatusRepository

  @Inject lateinit var clock: Clock

  private val phono = PhonoRobot(compose)
  private val robot = ConnectRobot(compose, phono)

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
  fun aComputerThatStopsAnsweringIsNotReachableAfterTheReProbeWhileTheTestClockStandsStill() {
    seeder.computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
    runBlocking { seeder.seedLibrary(TITLE, video = false) }
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { status.status.value is ComputerStatus.Connected }
    val frozen = clock.now()
    val seen = CopyOnWriteArrayList<String>()
    val watching = CoroutineScope(Dispatchers.Default)
    watching.launch { status.status.collect { seen += it::class.simpleName.orEmpty() } }

    seeder.computer.reachability = Reachability.Unreachable
    runBlocking { status.checkNow() }
    val reached = runCatching {
      compose.waitUntil(RE_PROBE_TIMEOUT_MS) { status.status.value is ComputerStatus.NotReachable }
    }
    watching.cancel()

    assertWithMessage("NotReachable within $RE_PROBE_TIMEOUT_MS ms; the status went ${seen.joinToString(" -> ")}")
      .that(reached.isSuccess).isTrue()
    assertWithMessage("the status on its way").that(seen).contains(ComputerStatus.Checking::class.simpleName)
    assertWithMessage("the test clock did not move").that(clock.now()).isEqualTo(frozen)

    // Home's status card says so (design 9.17: the card's one sentence).
    phono.launch()
    phono.assertShown(HomeKey)
    val words = robot.words(UiR.string.connection_not_reachable)
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) {
      runCatching { robot.text(ConnectionTags.STATUS).contains(words) }.getOrDefault(false)
    }
    assertThat(status.status.value).isInstanceOf(ComputerStatus.NotReachable::class.java)
  }

  private companion object {
    const val TITLE = "Ordering coffee"
    const val WORDS = 300
    const val PHRASES = 60
    const val LIMIT_S = 120L

    /** The first probe's 3 s timeout, the 5 s re-probe and its own 3 s timeout, with room for a loaded emulator. */
    const val RE_PROBE_TIMEOUT_MS = 20_000L
  }
}
