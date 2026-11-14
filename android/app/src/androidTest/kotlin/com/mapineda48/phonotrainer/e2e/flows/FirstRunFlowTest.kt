package com.mapineda48.phonotrainer.e2e.flows

import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.domain.model.ClipQuery
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.navigation.ConnectKey
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import com.mapineda48.phonotrainer.core.navigation.FeedStart
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.navigation.Tab
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.navigation.WelcomeKey
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.testing.computer.JobSeed
import com.mapineda48.phonotrainer.core.testing.computer.JobStatus
import com.mapineda48.phonotrainer.core.ui.UiTags
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.connect.ConnectRobot
import com.mapineda48.phonotrainer.e2e.home.HomeRobot
import com.mapineda48.phonotrainer.e2e.watch.WatchRobot
import com.mapineda48.phonotrainer.feature.connect.ConnectTags
import com.mapineda48.phonotrainer.feature.home.HomeTags
import com.mapineda48.phonotrainer.feature.home.R as HomeR
import dagger.hilt.android.testing.HiltAndroidTest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * pair → first sync → "Start watching", the first-run path (work-plan WP-19 Proof; spec F-01 items 1 to 4, F-01-AC3,
 * F-01-AC4, F-02-AC1, F-02-AC2, F-03-AC1), on the whole real stack and this test's fake computer.
 *
 * A fresh install skips the Welcome to Connect, finds the computer on the Wi-Fi without typing, pairs with the code it
 * shows, and goes Home. Nothing has reached the phone yet, so Today's set waits for the first clip; pairing itself
 * scheduled the first sync, and once its work runs (the test only releases what the stack enqueued, it asks for no
 * pass) the finished clips are on this phone while the computer is still analyzing another: the learner does not wait
 * for every clip. "Start" opens the Mix at today's set, the short plays, and exactly one coach mark shows, whose "Got
 * it" neither pauses nor skips it. Only the computer's address was contacted (X-AC1).
 */
@OptIn(ExperimentalTestApi::class)
@HiltAndroidTest
class FirstRunFlowTest : FlowTest() {
  @Test
  fun aFreshInstallPairsThenItsFirstSyncLetsItStartWatchingBeforeEveryClipIsThere() {
    var finished = emptyList<JobId>()
    var analyzing = JobId("")
    start(welcomeDone = false) {
      computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
      finished = seeder.addFinishedClips("Ordering coffee", "At the station", video = false)
      analyzing = computer.addJob(JobSeed(status = JobStatus.RUNNING, title = "A walk in the park", audioOnly = true))
    }
    val connect = ConnectRobot(compose, phono)
    val home = HomeRobot(compose, phono)
    val watch = WatchRobot(compose, phono)

    // F-01 items 1 and 2: the Welcome, then Connect.
    phono.assertShown(WelcomeKey())
    connect.skip()
    phono.assertShown(ConnectKey(ConnectMode.FIRST_RUN))

    // F-02-AC1, F-02-AC2: the computer on this Wi-Fi is listed without typing, and its code pairs.
    val code = computer.newPairingCode()
    connect.waitForRow(computer.serverId, computer.address)
    connect.enterCodeAndConnect(code)
    connect.waitForSuccess()
    assertThat(status.paired.value?.serverId).isEqualTo(computer.serverId)
    connect.tapIn(ConnectTags.SUCCESS_ACTION)
    phono.assertShown(HomeKey)
    home.waitForHome()
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { status.status.value is ComputerStatus.Connected }

    // No clip is on this phone yet: today's set waits for the first one.
    assertThat(onPhone()).isEmpty()
    compose.waitUntilAtLeastOneExists(hasText(words(HomeR.string.home_today_first_run)), PhonoRobot.TIMEOUT_MS)
    assertThat(compose.onAllNodes(hasTestTag(HomeTags.TODAY_START)).fetchSemanticsNodes()).isEmpty()

    // The first sync pairing scheduled: its work runs, the finished clips arrive, the one being analyzed does not.
    driveUntil("The first sync's clips on this phone", syncPass = false) { onPhone().containsAll(finished) }
    assertThat(onPhone()).doesNotContain(analyzing)

    // F-01-AC3, F-03-AC1: "Start" opens Watch in the Mix at today's set, and the short plays.
    home.tap(HomeTags.TODAY_START)
    phono.assertShown(WatchKey())
    assertThat(home.top(Tab.WATCH)).isEqualTo(WatchKey(FeedStart.TodaySet))
    watch.waitForSetPosition(1)
    watch.waitForPlaying(true)

    // F-01-AC4: exactly one coach mark, and "Got it" neither pauses nor skips the short.
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { coachMarks() == 1 }
    val shorts = watch.waitForSetPosition(1)
    compose.onNodeWithTag(UiTags.COACH_GOT_IT, useUnmergedTree = true).performClick()
    compose.waitForIdle()
    watch.waitForPlaying(true)
    assertThat(watch.waitForSetPosition(1)).isEqualTo(shorts)
    assertThat(coachMarks()).isAtMost(1)

    assertOnlyTheComputerWasContacted()
  }

  private fun coachMarks(): Int =
    compose.onAllNodes(hasTestTag(UiTags.COACH_GOT_IT), useUnmergedTree = true).fetchSemanticsNodes().size

  /** The clips that are "On this phone" now. */
  private fun onPhone(): List<JobId> = runBlocking { clips.clips(ClipQuery()).first() }
    .filter { it.availability == ClipAvailability.OnThisPhone }
    .map { it.id }

  private companion object {
    const val WORDS = 300
    const val PHRASES = 60
  }
}
