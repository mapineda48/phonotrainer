package com.mapineda48.phonotrainer.core.connectivity.door

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.domain.api.Clock
import com.mapineda48.phonotrainer.core.domain.model.NetworkKind
import com.mapineda48.phonotrainer.core.domain.model.NetworkSnapshot
import com.mapineda48.phonotrainer.core.network.api.IncomingCall
import com.mapineda48.phonotrainer.core.network.api.ProbeKey
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import com.mapineda48.phonotrainer.core.testing.link.ComputerProbe
import java.io.IOException
import java.net.BindException
import java.net.InetSocketAddress
import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertThrows
import org.junit.Test

/** The rules of the phone's door (docs/phone-link.md 5.2, 6.1, 6.4) in virtual time. */
@OptIn(ExperimentalCoroutinesApi::class)
class PhoneDoorwayTest {
  private val wifi = WifiNetwork(handle = 100, address = address("192.0.2.20"), prefixLength = 24)
  private val usb = UsbNetwork(address("198.51.100.1"), 24)
  private val desk = InetSocketAddress(address("192.0.2.7"), 50_000)
  private val deskByCable = InetSocketAddress(address("198.51.100.2"), 50_001)
  private val stranger = InetSocketAddress(address("192.0.2.66"), 50_002)
  private val key = keyOf("desk")

  private val monitor = FakeNetworkMonitor(snapshotOf(wifi))
  private val tethering = FakeTethering()
  private val sockets = FakeSockets()
  private val locks = CountedLocks()

  private fun snapshotOf(network: WifiNetwork) = NetworkSnapshot(
    NetworkKind.WIFI, network.handle, network.address.hostAddress, network.prefixLength,
    vpnActive = false, validated = true,
  )

  private fun without(kind: NetworkKind) = NetworkSnapshot(kind, 200, null, null, vpnActive = true, validated = true)

  private val TestScope.clock: Clock get() = object : Clock {
    override fun now(): Instant = START.plusMillis(testScheduler.currentTime)

    override fun zone(): ZoneId = ZoneOffset.UTC
  }

  private fun TestScope.doorway(scope: CoroutineScope = backgroundScope) = PhoneDoorway(
    monitor, tethering, sockets, locks, clock, scope, StandardTestDispatcher(testScheduler),
    testScheduler.timeSource, PhonoLog.NONE,
  )

  private fun TestScope.collect(
    doorway: PhoneDoorway,
    vararg keys: ProbeKey,
    into: MutableList<IncomingCall> = ArrayList(),
  ): Job = launch { doorway.listen(keys.toList()).collect { into += it } }.also { runCurrent() }

  /** The computer asks on [network]; what the phone answers, as the port to call, or null if it says nothing. */
  private fun TestScope.ask(
    network: DoorNetwork,
    from: InetSocketAddress,
    bytes: ByteArray = probe(key, clock.now()),
  ): Int? {
    val socket = sockets.hearing.getValue(network)
    val before = socket.answers.size
    socket.arrive(bytes, from)
    runCurrent()
    val answer = socket.answers.drop(before).singleOrNull() ?: return null
    assertThat(answer.second).isEqualTo(from)
    return ComputerProbe.portIn(answer.first)
  }

  private fun TestScope.call(port: Int, from: InetSocketAddress): FakeConnection =
    FakeConnection(from.address).also {
      sockets.waiting[port]?.arrive(it)
      runCurrent()
    }

  private fun assertAllClosed() {
    assertThat(sockets.hearing).isEmpty()
    assertThat(sockets.waiting).isEmpty()
    assertThat(locks.held).isEqualTo(0)
  }

  @Test
  fun nothingIsOpenUntilSomebodyCollectsNorAfterwards() = runTest {
    tethering.network.value = usb
    val doorway = doorway()
    val calls = doorway.listen(listOf(key))
    runCurrent()
    assertAllClosed()

    val listening = launch { calls.collect {} }
    runCurrent()
    assertThat(sockets.hearing.keys).containsExactly(wifi, usb)
    assertThat(doorway.open.value).containsExactly(wifi, usb)
    ask(wifi, desk)
    ask(usb, deskByCable)
    assertThat(sockets.waiting).hasSize(2)

    listening.cancelAndJoin()
    assertAllClosed()
    assertThat(doorway.open.value).isEmpty()
  }

  @Test
  fun aComputerIsAnsweredOnEachNetworkAndItsCallSaysWhichWayItCame() = runTest {
    tethering.network.value = usb
    val calls = ArrayList<IncomingCall>()
    val listening = collect(doorway(), key, into = calls)

    val byWifi = checkNotNull(ask(wifi, desk))
    val byCable = checkNotNull(ask(usb, deskByCable))
    assertThat(sockets.waiting.getValue(byWifi).network).isEqualTo(wifi)
    assertThat(sockets.waiting.getValue(byCable).network).isEqualTo(usb)
    call(byCable, deskByCable)
    call(byWifi, desk)

    assertThat(calls.map { it.transport.kind }).containsExactly(TransportKind.USB, TransportKind.WIFI).inOrder()
    assertThat(calls.map { it.computer }.distinct()).containsExactly(key.computer)
    listening.cancel()
  }

  @Test
  fun aCallGivesItsStreamOnce() = runTest {
    val doorway = doorway()
    val opening = launch {
      val call = doorway.listen(listOf(key)).first()
      // The door is closed by now, and the call goes on.
      assertAllClosed()
      call.transport.stream()
      assertThrows(IOException::class.java) { runBlocking { call.transport.stream() } }
    }
    runCurrent()

    val connection = call(checkNotNull(ask(wifi, desk)), desk)

    assertThat(opening.isCompleted).isTrue()
    assertThat(connection.closed).isFalse()
  }

  @Test
  fun theDoorsFollowTheNetworks() = runTest {
    val doorway = doorway()
    val listening = collect(doorway, key)
    assertThat(sockets.hearing.keys).containsExactly(wifi)
    assertThat(locks.held).isEqualTo(1)

    tethering.network.value = usb
    runCurrent()
    assertThat(sockets.hearing.keys).containsExactly(wifi, usb)
    assertThat(locks.held).isEqualTo(1)

    monitor.state.value = without(NetworkKind.MOBILE_ONLY)
    runCurrent()
    assertThat(sockets.hearing.keys).containsExactly(usb)
    assertThat(doorway.open.value).containsExactly(usb)
    assertThat(locks.held).isEqualTo(0)

    val moved = UsbNetwork(address("203.0.113.1"), 24)
    tethering.network.value = moved
    runCurrent()
    assertThat(sockets.hearing.keys).containsExactly(moved)

    val other = wifi.copy(handle = 101)
    monitor.state.value = snapshotOf(other)
    tethering.network.value = null
    runCurrent()
    assertThat(sockets.hearing.keys).containsExactly(other)
    assertThat(locks.held).isEqualTo(1)
    listening.cancel()
  }

  @Test
  fun anotherReadingOfTheSameNetworkOpensNothingAgain() = runTest {
    val listening = collect(doorway(), key)

    monitor.state.value = snapshotOf(wifi).copy(validated = false, vpnActive = true)
    runCurrent()

    assertThat(sockets.openings).isEqualTo(1)
    listening.cancel()
  }

  @Test
  fun nothingListensOnMobileDataNorOnAVpn() = runTest {
    monitor.state.value = without(NetworkKind.MOBILE_ONLY)
    val listening = collect(doorway(), key)
    monitor.state.value = without(NetworkKind.NONE)
    runCurrent()

    assertThat(sockets.openings).isEqualTo(0)
    assertThat(locks.taken).isEqualTo(0)
    listening.cancel()
  }

  @Test
  fun whateverIsNotAFreshProbeOfItsComputerGetsSilence() = runTest {
    val listening = collect(doorway(), key)
    val now = clock.now()
    val unanswered = mapOf(
      "another key" to (probe(keyOf("neighbour"), now) to desk),
      "too old" to (probe(key, now.minusSeconds(3601)) to desk),
      "from the future" to (probe(key, now.plusSeconds(3601)) to desk),
      "shorter" to (probe(key, now).copyOf(44) to desk),
      "longer" to (probe(key, now) + 0 to desk),
      "empty" to (ByteArray(0) to desk),
      "zeros" to (ByteArray(45) to desk),
      "from another network" to (probe(key, now) to deskByCable),
    )

    unanswered.forEach { (what, sent) ->
      assertWithMessage(what).that(ask(wifi, sent.second, sent.first)).isNull()
    }

    assertThat(sockets.waiting).isEmpty()
    assertThat(ask(wifi, desk)).isNotNull()
    listening.cancel()
  }

  @Test
  fun aProbeIsAnsweredOnceAlsoWhenTheDoorHasBeenClosedInBetween() = runTest {
    val doorway = doorway()
    val recorded = probe(key, clock.now())
    val first = collect(doorway, key)
    assertThat(ask(wifi, desk, recorded)).isNotNull()
    assertThat(ask(wifi, stranger, recorded)).isNull()
    first.cancelAndJoin()

    val second = collect(doorway, key)
    assertThat(ask(wifi, stranger, recorded)).isNull()
    second.cancel()
  }

  @Test
  fun onlyTheAddressThatWasAnsweredMayCall() = runTest {
    val calls = ArrayList<IncomingCall>()
    val listening = collect(doorway(), key, into = calls)
    val port = checkNotNull(ask(wifi, desk))

    val refused = call(port, stranger)
    assertThat(refused.closed).isTrue()
    assertThat(calls).isEmpty()

    val accepted = call(port, desk)
    advanceTimeBy(1.seconds)
    assertThat(accepted.closed).isFalse()
    assertThat(calls).hasSize(1)
    listening.cancel()
  }

  @Test
  fun anAnswerIsGoodForTenSeconds() = runTest {
    val calls = ArrayList<IncomingCall>()
    val listening = collect(doorway(), key, into = calls)

    val port = checkNotNull(ask(wifi, desk))
    advanceTimeBy(9_900.milliseconds)
    call(port, desk)
    assertThat(calls).hasSize(1)
    advanceTimeBy(200.milliseconds)
    assertThat(sockets.waiting).isEmpty()

    // Asked again in between, the same port lasts from then on.
    val again = checkNotNull(ask(wifi, desk))
    advanceTimeBy(4.seconds)
    assertThat(ask(wifi, desk)).isEqualTo(again)
    advanceTimeBy(9_900.milliseconds)
    assertThat(sockets.waiting.keys).containsExactly(again)
    advanceTimeBy(200.milliseconds)
    assertThat(sockets.waiting).isEmpty()
    listening.cancel()
  }

  @Test
  fun aComputerThatChangesItsAddressIsAnsweredAtTheNewOne() = runTest {
    val calls = ArrayList<IncomingCall>()
    val listening = collect(doorway(), key, into = calls)
    val moved = InetSocketAddress(address("192.0.2.8"), 50_003)
    val before = checkNotNull(ask(wifi, desk))

    val port = checkNotNull(ask(wifi, moved))
    assertThat(port).isNotEqualTo(before)
    assertThat(call(port, desk).closed).isTrue()
    advanceTimeBy(200.milliseconds)
    call(port, moved)

    assertThat(calls).hasSize(1)
    listening.cancel()
  }

  /** A computer that pairs again asks with both keys from the same address: the port tells the calls apart. */
  @Test
  fun eachKeyHasItsPort() = runTest {
    val calls = ArrayList<IncomingCall>()
    val pairing = ProbeKey(null, ByteArray(32) { 9 })
    val listening = collect(doorway(), key, pairing, into = calls)

    val forSession = checkNotNull(ask(wifi, desk))
    val forPairing = checkNotNull(ask(wifi, desk, probe(pairing, clock.now())))
    call(forPairing, desk)
    call(forSession, desk)

    assertThat(calls.map { it.computer }).containsExactly(null, key.computer).inOrder()
    listening.cancel()
  }

  @Test
  fun aPairingListensBesideTheComputersAlreadyPaired() = runTest {
    val doorway = doorway()
    val pairing = ProbeKey(null, ByteArray(32) { 9 })
    val paired = ArrayList<IncomingCall>()
    val unpaired = ArrayList<IncomingCall>()
    val session = collect(doorway, key, into = paired)
    val ceremony = collect(doorway, pairing, into = unpaired)
    assertThat(sockets.openings).isEqualTo(1)

    call(checkNotNull(ask(wifi, desk)), desk)
    val port = checkNotNull(ask(wifi, desk, probe(pairing, clock.now())))
    call(port, desk)
    assertThat(paired.map { it.computer }).containsExactly(key.computer)
    assertThat(unpaired.map { it.computer }).containsExactly(null)

    ceremony.cancelAndJoin()
    advanceTimeBy(1_100.milliseconds)
    assertThat(sockets.waiting.keys).doesNotContain(port)
    assertThat(ask(wifi, desk, probe(pairing, clock.now()))).isNull()
    assertThat(ask(wifi, desk)).isNotNull()

    session.cancelAndJoin()
    assertAllClosed()
  }

  /** The door reads 64 datagrams a second at most, and serves its computer as soon as the flood is over. */
  @Test
  fun aFloodGivesTheDoorLittleWork() = runTest {
    val listening = collect(doorway(), key)
    val socket = sockets.hearing.getValue(wifi)
    val junk = probe(keyOf("neighbour"), clock.now())
    repeat(1_000) { socket.arrive(junk, stranger) }

    advanceTimeBy(999.milliseconds)
    assertThat(socket.read).isAtMost(64)
    assertThat(socket.answers).isEmpty()

    advanceTimeBy(20.seconds)
    assertThat(ask(wifi, desk)).isNotNull()
    listening.cancel()
  }

  @Test
  fun aStrangerWhoCallsWithoutEndIsHungUpOnSlowly() = runTest {
    val listening = collect(doorway(), key)
    val port = checkNotNull(ask(wifi, desk))
    val connections = List(1_000) { FakeConnection(stranger.address) }
    connections.forEach { sockets.waiting.getValue(port).arrive(it) }

    advanceTimeBy(1.seconds)

    assertThat(connections.count { it.closed }).isIn(1..11)
    listening.cancel()
  }

  @Test
  fun thePortsOpenAtOnceHaveALimit() = runTest {
    val listening = collect(doorway(), key)
    val answered = (1..20).count { host -> ask(wifi, InetSocketAddress(address("192.0.2.$host"), 50_000)) != null }

    assertThat(answered).isEqualTo(PhoneDoorway.MAX_KNOCKS)
    assertThat(sockets.waiting).hasSize(PhoneDoorway.MAX_KNOCKS)

    advanceTimeBy(10_100.milliseconds)
    assertThat(ask(wifi, desk)).isNotNull()
    listening.cancel()
  }

  @Test
  fun ofTheCallsThatNobodyTakesTheNewestWait() = runTest {
    val doorway = doorway()
    val taken = ArrayList<IncomingCall>()
    val listening = launch {
      doorway.listen(listOf(key)).collect {
        taken += it
        awaitCancellation()
      }
    }
    runCurrent()
    val port = checkNotNull(ask(wifi, desk))
    val connections = List(7) { call(port, desk).also { advanceTimeBy(200.milliseconds) } }

    assertThat(taken).hasSize(1)
    assertThat(connections.map { it.closed }).containsExactly(false, true, true, false, false, false, false).inOrder()

    listening.cancelAndJoin()
    // The one that was taken is of whoever took it.
    assertThat(connections.map { it.closed }).containsExactly(false, true, true, true, true, true, true).inOrder()
  }

  /** Android kills a listening socket without closing it: seen on a phone. */
  @Test
  fun aPortThatDiesGivesWayToAnother() = runTest {
    val listening = collect(doorway(), key)

    val port = checkNotNull(ask(wifi, desk))
    sockets.waiting.getValue(port).dead = true
    advanceTimeBy(1_100.milliseconds)
    val second = checkNotNull(ask(wifi, desk))
    assertThat(second).isNotEqualTo(port)

    // And if it does not even fail, the computer that goes on asking is told another port all the same.
    sockets.waiting.getValue(second).deaf = true
    val told = List(4) { advanceTimeBy(2.seconds).let { ask(wifi, desk) } }
    assertThat(told.first()).isEqualTo(second)
    assertThat(told.last()).isNotEqualTo(second)
    listening.cancel()
  }

  @Test
  fun aSocketThatDiesIsOpenedAgain() = runTest {
    val doorway = doorway()
    val listening = collect(doorway, key)
    ask(wifi, desk)

    sockets.hearing.getValue(wifi).die()
    runCurrent()
    assertAllClosed()
    assertThat(doorway.open.value).isEmpty()

    advanceTimeBy(1_100.milliseconds)
    assertThat(doorway.open.value).containsExactly(wifi)
    assertThat(ask(wifi, desk)).isNotNull()
    listening.cancel()
  }

  @Test
  fun aPortStillInUseIsTriedUntilItIsFree() = runTest {
    val doorway = doorway()
    sockets.trouble = BindException("Address already in use")
    val listening = collect(doorway, key)
    advanceTimeBy(5.seconds)
    assertThat(sockets.openings).isIn(5..6)
    assertThat(doorway.open.value).isEmpty()
    assertThat(locks.held).isEqualTo(0)

    sockets.trouble = null
    advanceTimeBy(1.seconds)
    assertThat(doorway.open.value).containsExactly(wifi)
    assertThat(ask(wifi, desk)).isNotNull()
    listening.cancel()
  }

  @Test
  fun aSocketThatHasHeardNothingForAMinuteIsChangedForAnother() = runTest {
    val doorway = doorway()
    val listening = collect(doorway, key)
    val seen = ArrayList<Set<DoorNetwork>>()
    val watching = launch { doorway.open.collect { seen += it } }

    advanceTimeBy(1.minutes + 100.milliseconds)

    assertThat(sockets.openings).isEqualTo(2)
    assertThat(sockets.hearing.keys).containsExactly(wifi)
    assertThat(locks.held).isEqualTo(1)
    // A screen does not see it.
    assertThat(seen).containsExactly(setOf(wifi))
    watching.cancel()
    listening.cancel()
  }

  @Test
  fun theLockIsReleasedHoweverTheListeningEnds() = runTest {
    val doorway = doorway()

    val cancelled = collect(doorway, key)
    assertThat(locks.held).isEqualTo(1)
    cancelled.cancelAndJoin()
    assertAllClosed()

    val finished = launch { doorway.listen(listOf(key)).first() }
    runCurrent()
    call(checkNotNull(ask(wifi, desk)), desk)
    assertThat(finished.isCompleted).isTrue()
    assertAllClosed()

    val failed = launch {
      try {
        doorway.listen(listOf(key)).collect { error("The collector fails.") }
      } catch (_: IllegalStateException) {
        assertAllClosed()
      }
    }
    runCurrent()
    call(checkNotNull(ask(wifi, desk)), desk)
    assertThat(failed.isCompleted).isTrue()

    val cancelledAtOnce = launch { doorway.listen(listOf(key)).collect {} }
    cancelledAtOnce.cancelAndJoin()
    assertAllClosed()
    assertThat(locks.taken).isEqualTo(3)
  }

  /** What was about to wait on the port is cancelled before it starts, and closes it all the same. */
  @Test
  fun aPortIsClosedAlsoWhenTheDoorClosesAtTheMomentOfTheAnswer() = runTest {
    val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
    val listening = collect(doorway(scope), key)
    sockets.hearing.getValue(wifi).onAnswer = { scope.cancel() }

    ask(wifi, desk)

    assertAllClosed()
    listening.cancel()
  }

  @Test
  fun aProbeOfYesterdayIsNotRememberedForEver() = runTest {
    val listening = collect(doorway(), key)
    val recorded = probe(key, clock.now())
    ask(wifi, desk, recorded)

    advanceTimeBy(1.hours + 1.minutes)

    // Its time alone refuses it now.
    assertThat(ask(wifi, desk, recorded)).isNull()
    assertThat(ask(wifi, desk)).isNotNull()
    listening.cancel()
  }

  private companion object {
    val START: Instant = Instant.parse("2026-10-10T09:00:00Z")
  }
}
