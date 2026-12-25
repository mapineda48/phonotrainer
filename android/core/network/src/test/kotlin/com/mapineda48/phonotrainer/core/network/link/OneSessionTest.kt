package com.mapineda48.phonotrainer.core.network.link

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.remote.Capabilities
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkHello
import com.mapineda48.phonotrainer.core.network.api.LinkOffer
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.api.LinkStream
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.http.LinkHttp
import com.mapineda48.phonotrainer.core.testing.link.SoftwareIdentity
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Test

/** One session at a time, and which one (docs/phone-link.md 3.5), on a clock of its own. */
@OptIn(ExperimentalCoroutinesApi::class)
internal class OneSessionTest {
  private val phone = SoftwareIdentity.create("phone")
  private val opened = ArrayDeque<LinkAttempt>()

  @Test
  fun aBetterTransportTakesOverAndTheOldSessionMayFinish() = runTest {
    val sessions = sessions()
    val wifi = sessions.open(TransportKind.WIFI)
    wifi.busyFor = 4_000

    val usb = sessions.open(TransportKind.USB)

    assertThat(sessions.current.value).isSameInstanceAs(usb)
    runCurrent()
    assertThat(wifi.state.value).isEqualTo(LinkState.RETIRING)
    delay(3_999)
    assertThat(wifi.state.value).isEqualTo(LinkState.RETIRING)
    delay(2)
    assertThat(wifi.state.value).isEqualTo(LinkState.CLOSED)
    assertThat(usb.state.value).isEqualTo(LinkState.OPEN)
    assertThat(sessions.current.value).isSameInstanceAs(usb)
  }

  @Test
  fun theSameTransportReplacesTheOldSessionAtOnce() = runTest {
    val sessions = sessions()
    val first = sessions.open(TransportKind.USB)

    val second = sessions.open(TransportKind.USB)

    assertThat(first.state.value).isEqualTo(LinkState.CLOSED)
    assertThat(first.checks).isEqualTo(0)
    runCurrent()
    assertThat(sessions.current.value).isSameInstanceAs(second)
  }

  @Test
  fun aWorseTransportIsClosedWhileTheCurrentSessionAnswers() = runTest {
    val sessions = sessions()
    val usb = sessions.open(TransportKind.USB)
    val wifi = FakeSession(TransportKind.WIFI)

    val offer = sessions.offer(wifi)

    assertThat(offer).isEqualTo(LinkOffer.Unneeded)
    assertThat(usb.checks).isEqualTo(1)
    assertThat(wifi.state.value).isEqualTo(LinkState.CLOSED)
    assertThat(sessions.current.value).isSameInstanceAs(usb)
  }

  @Test
  fun aWorseTransportTakesOverFromASessionThatNoLongerAnswers() = runTest {
    val sessions = sessions()
    val usb = sessions.open(TransportKind.USB)
    usb.alive = false

    val remote = sessions.open(TransportKind.REMOTE)

    assertThat(usb.state.value).isEqualTo(LinkState.CLOSED)
    runCurrent()
    assertThat(sessions.current.value).isSameInstanceAs(remote)
  }

  @Test
  fun anotherComputersSessionTakesOverWhateverItsTransport() = runTest {
    val sessions = sessions()
    val usb = sessions.open(TransportKind.USB)

    val other = FakeSession(TransportKind.REMOTE, computer = "another")
    val offer = sessions.offer(other)

    assertThat(offer).isEqualTo(LinkOffer.Current(other))
    assertThat(usb.state.value).isEqualTo(LinkState.CLOSED)
  }

  @Test
  fun aFailedAttemptLeavesTheCurrentSessionAlone() = runTest {
    val sessions = sessions()
    val wifi = sessions.open(TransportKind.WIFI)
    opened += LinkAttempt.Failed(LinkFailure.HUNG_UP)

    val offer = sessions.connect(nowhere(TransportKind.USB), paired())

    assertThat(offer).isEqualTo(LinkOffer.Failed(LinkFailure.HUNG_UP))
    assertThat(sessions.current.value).isSameInstanceAs(wifi)
    assertThat(wifi.state.value).isEqualTo(LinkState.OPEN)
  }

  @Test
  fun aSessionThatEndsIsNoLongerTheCurrentOne() = runTest {
    val sessions = sessions()
    val wifi = sessions.open(TransportKind.WIFI)

    wifi.close()
    runCurrent()

    assertThat(sessions.current.value).isNull()
  }

  /** The computer retired it, so it takes no more requests, though it is not closed yet. */
  @Test
  fun aSessionTheComputerRetiresIsNoLongerTheCurrentOne() = runTest {
    val sessions = sessions()
    val wifi = sessions.open(TransportKind.WIFI)
    wifi.busyFor = 1_000

    wifi.retire()
    runCurrent()

    assertThat(sessions.current.value).isNull()
    assertThat(wifi.state.value).isEqualTo(LinkState.RETIRING)
    delay(1_001)
    assertThat(wifi.state.value).isEqualTo(LinkState.CLOSED)
  }

  @Test
  fun givingUpWhileItIsBeingDecidedClosesTheNewSession() = runTest {
    val sessions = sessions()
    val usb = sessions.open(TransportKind.USB)
    usb.answer = CompletableDeferred()
    val wifi = FakeSession(TransportKind.WIFI)
    val attempt = launch { sessions.offer(wifi) }
    runCurrent()

    attempt.cancel()
    runCurrent()

    assertThat(wifi.state.value).isEqualTo(LinkState.CLOSED)
    assertThat(sessions.current.value).isSameInstanceAs(usb)
  }

  @Test
  fun theRemoteWayWaitsFifteenSecondsWithoutASession() = runTest {
    val sessions = sessions()

    sessions.awaitRemoteTurn()

    assertThat(currentTime).isEqualTo(15_000)
  }

  @Test
  fun aSessionPutsTheRemoteWayOffUntilFifteenSecondsAfterItEnds() = runTest {
    val sessions = sessions()
    var turnAt = 0L
    launch {
      sessions.awaitRemoteTurn()
      turnAt = currentTime
    }
    delay(14_000)
    val wifi = sessions.open(TransportKind.WIFI)
    delay(60_000)
    assertThat(turnAt).isEqualTo(0)

    wifi.close()
    delay(15_001)

    assertThat(turnAt).isEqualTo(89_000)
  }

  private fun TestScope.sessions() = DefaultLinkSessions(
    opener = { _, _ -> opened.removeFirst() },
    timings = LinkTimings(),
    scope = backgroundScope,
    io = StandardTestDispatcher(testScheduler),
    log = PhonoLog.NONE,
  )

  private suspend fun DefaultLinkSessions.offer(session: FakeSession): LinkOffer {
    opened += LinkAttempt.Opened(session)
    return connect(nowhere(session.transport), paired())
  }

  private suspend fun DefaultLinkSessions.open(kind: TransportKind): FakeSession {
    val session = FakeSession(kind)
    assertThat(offer(session)).isEqualTo(LinkOffer.Current(session))
    return session
  }

  private fun paired() = LinkedComputer(ServerId("computer"), phone.pin, phone)

  private fun nowhere(kind: TransportKind) = object : LinkTransport {
    override val kind = kind

    override suspend fun stream(): LinkStream = error("The opener is a fake.")
  }

  private class FakeSession(override val transport: TransportKind, computer: String = "computer") : CarriedSession {
    override val hello = LinkHello(
      8, ServerId(computer), LibraryId("library"), DeviceId("device"), "Study", transport,
      Capabilities(false, null, false, true, false, true, false, 1, 1, 1, 1),
    )
    override val state = MutableStateFlow(LinkState.OPEN)
    override val http: LinkHttp get() = error("This test makes no requests.")

    /** How long what is running takes to finish. */
    var busyFor = 0L
    var alive = true
    var answer: CompletableDeferred<Unit>? = null
    var checks = 0

    override fun retire() {
      state.compareAndSet(LinkState.OPEN, LinkState.RETIRING)
    }

    override suspend fun finish() {
      if (state.value != LinkState.CLOSED) delay(busyFor)
      close()
    }

    override suspend fun answers(): Boolean {
      checks++
      answer?.await()
      return alive
    }

    override fun close() {
      state.value = LinkState.CLOSED
    }
  }
}
