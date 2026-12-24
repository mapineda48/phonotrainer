package com.mapineda48.phonotrainer.e2e.flows

import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.performClick
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.domain.model.ClipOrigin
import com.mapineda48.phonotrainer.core.domain.model.ClipQuery
import com.mapineda48.phonotrainer.core.domain.model.ClipSummary
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.SyncState
import com.mapineda48.phonotrainer.core.navigation.ConnectKey
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import com.mapineda48.phonotrainer.core.navigation.YourComputerKey
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.UiTags
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.connect.ConnectRobot
import com.mapineda48.phonotrainer.e2e.library.LibraryRobot
import com.mapineda48.phonotrainer.e2e.settings.SettingsRobot
import com.mapineda48.phonotrainer.e2e.watch.WatchRobot
import com.mapineda48.phonotrainer.feature.connect.ConnectTags
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import com.mapineda48.phonotrainer.feature.settings.SettingsTags
import dagger.hilt.android.testing.HiltAndroidTest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * forget → re-pair keeps the clips already on the phone (work-plan WP-19 Proof; spec 7.4 "Re-pairing with the same
 * computer (same server id) keeps everything", 7.9 "Forget this computer", F-22-AC3), on the whole real stack and this
 * test's fake computer.
 *
 * Two clips are on this phone. "Forget this computer" in Settings > Your computer revokes this phone on the computer and
 * keeps both clips on this phone, where the Library says they are from a computer this phone forgot. Pairing again with
 * the same computer (its "Connect", the computer found on the Wi-Fi, a new code) gives them back to it: the new
 * pairing's sync lists the same jobs, and the clips are that computer's clips again (`ACTIVE`, so its listings update
 * them and delete them when it does), without the forgotten tag in the Library. No clip is doubled, not a byte of them
 * is downloaded again, and they play. Only the computer's address was contacted (X-AC1).
 */
@OptIn(ExperimentalTestApi::class)
@HiltAndroidTest
class ForgetRepairFlowTest : FlowTest() {
  @Test
  fun forgettingTheComputerKeepsTheClipsAndPairingAgainGivesThemBackWithoutDownloadingThemAgain() {
    var ids = emptyList<JobId>()
    start {
      computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
      ids = seeder.seedLibrary("Ordering coffee", "At the station", video = false)
    }
    val first = checkNotNull(status.paired.value)
    val settingsRobot = SettingsRobot(compose, phono)
    val connect = ConnectRobot(compose, phono)
    val library = LibraryRobot(compose, phono)

    // Settings > Your computer > "Forget this computer…", confirmed.
    settingsRobot.openFromHome()
    settingsRobot.tapIn(SettingsTags.PAGE, SettingsTags.LINK_COMPUTER)
    phono.assertShown(YourComputerKey)
    settingsRobot.waitForTag(SettingsTags.COMPUTER_FACTS)
    settingsRobot.forgetComputer()
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { status.status.value == ComputerStatus.NotConnected }
    assertThat(status.paired.value).isNull()
    // Forgotten while connected: the computer revoked this phone (spec 7.9).
    assertThat(computer.pairedDevices.single { it.deviceId == first.deviceId }.revoked).isTrue()
    // Nothing is deleted: both clips stay on this phone, from a computer it forgot, and the Library says so.
    clipsOf(ids).forEach { clip ->
      assertThat(clip.availability).isEqualTo(ClipAvailability.OnThisPhone)
      assertThat(clip.origin).isEqualTo(ClipOrigin.FORGOTTEN_COMPUTER)
    }
    library.open()
    library.awaitTotal(ids.size)
    ids.forEach { id ->
      library.scrollTo(id)
      compose.waitUntil(PhonoRobot.TIMEOUT_MS) { library.saysForgotten(id) }
    }
    phono.back()
    phono.assertShown(YourComputerKey)

    // "Connect" on Your computer, then the computer on this Wi-Fi with a new code.
    val connectAction = hasTestTag("${UiTags.EMPTY_ACTION}.0") and hasAnyAncestor(hasTestTag(SettingsTags.COMPUTER_NONE))
    compose.waitUntilAtLeastOneExists(connectAction, PhonoRobot.TIMEOUT_MS)
    compose.onNode(connectAction).performClick()
    compose.waitForIdle()
    phono.assertShown(ConnectKey(ConnectMode.FROM_HOME))
    val code = computer.newPairingCode()
    connect.waitForRow(computer.serverId, computer.address)
    val beforeRepair = computer.requests.size
    connect.enterCodeAndConnect(code)
    connect.waitForSuccess()
    val again = checkNotNull(status.paired.value)
    assertThat(again.serverId).isEqualTo(first.serverId)
    assertThat(again.deviceId).isNotEqualTo(first.deviceId)

    // The new pairing's sync: the same computer lists the same two jobs again, and its listing gives it its clips back
    // (spec 7.4). Two listings: the first pass has ended (passes run one at a time), and whatever it scheduled runs to
    // its end.
    driveUntil("Two complete listings after pairing again") {
      computer.requests.drop(beforeRepair).count { it.path == LIBRARY } >= 2 && sync.state.value == SyncState.Idle
    }
    seeder.workDriver.runEnqueued(periodic = false).forEach { seeder.workDriver.awaitFinished(it) }
    clipsOf(ids).forEach { clip ->
      assertThat(clip.availability).isEqualTo(ClipAvailability.OnThisPhone)
      assertThat(clip.origin).isEqualTo(ClipOrigin.ACTIVE)
    }
    val refetched = computer.requests.drop(beforeRepair).filter { "/artifacts/" in it.path }
    assertThat(refetched).isEmpty()

    // And they play.
    connect.tapIn(ConnectTags.SUCCESS_ACTION)
    WatchRobot(compose, phono).openInOrder(ids.first()).waitForPlaying(true)

    // The Library lists both as the paired computer's clips: neither row says it is from a computer this phone forgot.
    library.open()
    library.awaitTotal(ids.size)
    ids.forEach { id ->
      library.scrollTo(id)
      compose.waitUntil(PhonoRobot.TIMEOUT_MS) { !library.saysForgotten(id) }
    }

    assertOnlyTheComputerWasContacted()
  }

  /**
   * Whether the Library row of [id] says it is from a computer this phone forgot: the row's one sentence, which TalkBack
   * reads and which carries the tag shown under its title.
   */
  private fun LibraryRobot.saysForgotten(id: JobId): Boolean {
    val inRow = hasAnyAncestor(hasTestTag(LibraryTags.row(id)))
    val tagged = hasContentDescription(words(UiR.string.clip_origin_forgotten), substring = true) and inRow
    return compose.onAllNodes(tagged, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
  }

  /** The clips [ids] as the real repository lists them now, in that order; every one must still be there. */
  private fun clipsOf(ids: List<JobId>): List<ClipSummary> {
    val listed = runBlocking { clips.clips(ClipQuery()).first() }
    return ids.map { id -> checkNotNull(listed.singleOrNull { it.id == id }) { "${id.value} left this phone" } }
  }

  private companion object {
    const val LIBRARY = "/api/phone/library"
    const val WORDS = 300
    const val PHRASES = 60
  }
}
