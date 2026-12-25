package com.mapineda48.phonotrainer.e2e.flows

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.datastore.pairing.PairingStore
import com.mapineda48.phonotrainer.core.domain.api.RequestRepository
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.Request
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.testing.computer.ProofMode
import com.mapineda48.phonotrainer.core.testing.computer.Reachability
import com.mapineda48.phonotrainer.core.testing.computer.RecordedCall
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.di.FakeDiscovery
import com.mapineda48.phonotrainer.e2e.home.HomeRobot
import com.mapineda48.phonotrainer.e2e.requests.RequestsRobot
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import dagger.hilt.android.testing.HiltAndroidTest
import javax.inject.Inject
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * An impersonating responder on the network never receives a signed request or a file (work-plan WP-19 Proof; spec
 * 7.4 "Identity, not address", 7.3 item 5, 7.9 "A listing from a different server id …", QT-11, F-02-AC11), on the
 * whole real stack and this test's fake computer.
 *
 * In every test the phone is paired, has a clip and is connected; then something that is not the paired computer
 * answers: another PhonoTrainer at the paired address (a new server id, QT-11), found after a network change or on the
 * same network, or a responder that claims the paired server id from another address but cannot prove it (F-02-AC11),
 * found by discovery after a network change. The phone says "A different computer answered"; a link added then waits
 * on this phone; sync passes and the queue's work run; and that responder never receives a signed request, an upload
 * or a download, while nothing on the phone is deleted. Apart from that responder's unsigned `hello`s, only the paired
 * computer's address was contacted (X-AC1).
 */
@HiltAndroidTest
class ImpersonatorFlowTest : FlowTest() {
  @Inject lateinit var requests: RequestRepository

  @Inject lateinit var network: FakeNetworkMonitor

  @Inject lateinit var discovery: FakeDiscovery

  @Inject lateinit var store: PairingStore

  @Test
  fun anotherServerIdAtThePairedAddressNeverReceivesASignedRequestOrAFile() {
    val clip = startConnectedWithAClip()

    // The phone leaves the Wi-Fi, which ends the address's proof (architecture 5.3: verification is reset on every
    // network change), so nothing it still had in flight can reach what answers there next.
    network.state.value = FakeNetworkMonitor.offline()
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { status.status.value == ComputerStatus.Offline }
    // Meanwhile another PhonoTrainer takes the paired address: a new server id that knows no phone, and none of the
    // old computer's connections (QT-11).
    computer.changeServerId()
    computer.restart(interrupt = false)
    val before = computer.requests.size
    // The phone joins a Wi-Fi network again and checks the address before it sends anything.
    network.state.value = FakeNetworkMonitor.otherWifi()
    awaitDifferentComputer()

    val waiting = addALinkThatWaits()
    runTheStackForAWhile()

    val since = computer.requests.drop(before)
    assertThat(since).isNotEmpty()
    assertNothingSignedOrFileIn(since)
    assertNothingSent(waiting, clip)
    assertOnlyTheComputerWasContacted()
  }

  @Test
  fun anotherServerIdThatTakesThePairedAddressOnTheSameNetworkNeverReceivesASignedRequestOrAFile() {
    val clip = startConnectedWithAClip()
    // The job channel was opened (its signed upgrade reached the computer), so its reconnection reaches what answers at
    // the address next.
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { computer.requests.any { it.path == EVENTS && it.signedBy != null } }

    // QT-11 as the spec says it: another PhonoTrainer takes the paired address while the phone stays on the same
    // Wi-Fi (the computer restarted with a new server id that knows no phone). No network or address changes, so
    // nothing resets the address's earlier proof (architecture 5.3). The phone hears its channel go and checks again;
    // then sync runs against what now answers at the stored address.
    val before = computer.requests.size
    computer.changeServerId()
    computer.restart(interrupt = false)
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { status.status.value !is ComputerStatus.Connected }
    sync.syncNow(SyncReason.SYNC_NOW)
    awaitDifferentComputer()

    val waiting = addALinkThatWaits()
    runTheStackForAWhile()

    val since = computer.requests.drop(before)
    assertThat(since).isNotEmpty()
    assertNothingSignedOrFileIn(since)
    assertNothingSent(waiting, clip)
    assertOnlyTheComputerWasContacted()
  }

  @Test
  fun anImpersonatorFoundByDiscoveryNeverReceivesASignedRequestOrAFile() {
    val clip = startConnectedWithAClip()

    // The paired computer stops answering, and a responder that claims its server id answers discovery from another
    // address, with a proof made without this phone's key (F-02-AC11).
    computer.reachability = Reachability.Unreachable
    discovery.computerAnswers = false
    val impostor = computer.impersonate(ProofMode.WRONG)
    discovery.addResponder(FakeComputer.HOST) { impostor.answerProbe(it) }
    // A network change: the phone tries the last address first, then discovery (spec 7.3 item 5).
    network.state.value = FakeNetworkMonitor.otherWifi()
    awaitDifferentComputer()
    assertThat(impostor.requests).isNotEmpty()

    val waiting = addALinkThatWaits()
    runTheStackForAWhile()

    // Only identity checks reached it: unsigned hellos with a challenge, never a signed call or a file.
    assertThat(impostor.requests.map { it.method to it.path }.distinct()).containsExactly("GET" to HELLO)
    assertNothingSignedOrFileIn(impostor.requests)
    assertNothingSent(waiting, clip)
    assertThat(runBlocking { store.current() }?.address).isEqualTo(computer.address)
    assertOnlyTheComputerWasContacted(checked = listOf(impostor.address))
  }

  /** Pairs, brings a clip to this phone, launches the app and waits until Home says "Connected". */
  private fun startConnectedWithAClip(): JobId {
    var id = JobId("")
    start {
      computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
      id = seeder.seedLibrary("Ordering coffee", video = false).single()
    }
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { status.status.value is ComputerStatus.Connected }
    return id
  }

  /** The status says so, on Home's card too (spec 7.5 row "Different computer"). */
  private fun awaitDifferentComputer() {
    compose.waitUntil(DIFFERENT_TIMEOUT_MS) { status.status.value is ComputerStatus.DifferentComputer }
    phono.assertShown(HomeKey)
    HomeRobot(compose, phono).waitForStatus(words(UiR.string.connection_different))
  }

  /** "Add a clip" with a link: it is stored and waits on this phone (spec 7.5: the queue is paused). */
  private fun addALinkThatWaits(): Request {
    val robot = RequestsRobot(compose, phono, requests)
    robot.openAddClip()
    robot.type(LINK)
    robot.submit()
    robot.notNowIfAsked()
    phono.waitForTag(RequestsTags.ADD_DONE)
    return robot.awaitQueue { it.size == 1 }.single()
  }

  /**
   * Asks for sync passes and runs every request the stack enqueued, a few rounds, each until its work has finished:
   * whatever the phone would send, it has had every chance to.
   */
  private fun runTheStackForAWhile() {
    repeat(ROUNDS) {
      sync.syncNow(SyncReason.SYNC_NOW)
      seeder.workDriver.runEnqueued(periodic = false).forEach { seeder.workDriver.awaitFinished(it) }
    }
    compose.waitForIdle()
  }

  private fun assertNothingSignedOrFileIn(calls: List<RecordedCall>) {
    assertThat(calls.filter { it.hadAuthorization }).isEmpty()
    assertThat(calls.filter { it.method != "GET" }).isEmpty()
    assertThat(calls.filter { "/artifacts/" in it.path || "/uploads" in it.path }).isEmpty()
  }

  /**
   * The link still waits on this phone, no job was made for it, the clip is still on this phone, and the phone still
   * says a different computer answered.
   */
  private fun assertNothingSent(waiting: Request, clip: JobId) {
    val now = runBlocking { requests.requests().first() }.single { it.id == waiting.id }
    assertThat(now.state).isEqualTo(RequestState.WAITING)
    assertThat(now.jobId).isNull()
    assertThat(computer.jobsWithKey(waiting.id)).isEmpty()
    assertThat(detail(clip)?.summary?.availability).isEqualTo(ClipAvailability.OnThisPhone)
    assertThat(status.status.value).isInstanceOf(ComputerStatus.DifferentComputer::class.java)
  }

  private companion object {
    const val LINK = "https://youtu.be/e2eFlowImpostor1"
    const val HELLO = "/api/phone/hello"
    const val EVENTS = "/api/phone/events"
    const val WORDS = 300
    const val PHRASES = 60
    const val ROUNDS = 3

    /** A probe of an unreachable address waits 3 s, a re-probe 5 s later, then discovery and the candidate's hello. */
    const val DIFFERENT_TIMEOUT_MS = 30_000L
  }
}
