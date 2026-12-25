package com.mapineda48.phonotrainer.core.connectivity.status

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.connectivity.support.Harness
import com.mapineda48.phonotrainer.core.connectivity.support.pairNow
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.ForgetResult
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.PairedComputer
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.SyncedListing
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import com.mapineda48.phonotrainer.core.testing.fake.sync.FakeSyncController
import com.mapineda48.phonotrainer.core.testing.link.ComputerPairing
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Test

/**
 * "Last synced" of the paired computer (spec F-21, the data side of F-21-AC8, F-22's "last sync"; CR-WP08-1):
 * [PairedComputer.lastSync] is when the sync engine last reconciled a complete listing of the paired computer
 * (`SyncController.lastListing`, which names the listing's computer, or, from a sync controller that gives only the
 * time, `SyncController.lastSynced` from the current pairing on); the status machine is the same with it or without it.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class LastSyncTest {
  private val computers = mutableListOf<FakeComputer>()

  @After
  fun closeComputers() = computers.forEach { it.close() }

  private fun computer(name: String = "Study desk", seed: Long = 7): FakeComputer =
    FakeComputer(name = name, seed = seed).also { it.rateLimits = false; computers += it }

  private fun TestScope.harness(vararg computers: FakeComputer = arrayOf(computer())) =
    Harness(this, computers.toList())

  /** The computers of the new link, by the names of the ones these tests had. */
  private val deskGrant = ComputerPairing.Grant(name = "Study desk")
  private val kitchenGrant =
    ComputerPairing.Grant(computerId = "44444444-4444-4444-8444-444444444444", name = "Kitchen")
  private val ComputerPairing.Grant.id get() = ServerId(computerId)

  private val connected = ComputerStatus.Connected("Study desk", 0, 0, false)

  /** The sync engine reconciled a listing of [server] [at]: both of its sources, as `sync_meta` gives them. */
  private fun Harness.listed(server: ServerId, at: Instant) {
    sync.lastListingFlow.value = SyncedListing(server, at)
    lastListing.value = at
  }

  @Test
  fun thePairedComputerWasLastSyncedWhenTheSyncEngineLastReconciledAListing() = runTest {
    val h = harness()
    h.seedPairing()
    h.status
    runCurrent()
    assertThat(h.status.paired.value?.serverId).isEqualTo(h.computer.serverId)
    assertThat(h.status.paired.value?.lastSync).isNull()

    val first = h.clock.now()
    h.lastListing.value = first
    runCurrent()
    assertThat(h.status.paired.value?.lastSync).isEqualTo(first)

    advanceTimeBy(600_000)
    val second = h.clock.now()
    h.lastListing.value = second
    runCurrent()
    assertThat(h.status.paired.value?.lastSync).isEqualTo(second)
    assertThat(h.status.status.value).isEqualTo(connected)
  }

  @Test
  fun aTimeTheSyncEngineKeptFromAnEarlierRunIsThereFromTheStart() = runTest {
    val h = harness()
    val kept = Instant.parse("2026-10-09T21:30:00Z")
    h.lastListing.value = kept
    h.seedPairing()
    h.status
    runCurrent()

    assertThat(h.status.paired.value?.lastSync).isEqualTo(kept)
  }

  @Test
  fun everyProbeThatRecordsTheComputerAsSeenKeepsTheSyncTime() = runTest {
    val h = harness()
    h.seedPairing()
    h.status
    runCurrent()
    val synced = h.clock.now()
    h.lastListing.value = synced
    runCurrent()
    val seen = h.status.paired.value?.lastSeen

    advanceTimeBy(121_000)
    runCurrent()

    val paired = h.status.paired.value
    assertThat(paired?.lastSeen).isGreaterThan(seen)
    assertThat(paired?.lastSync).isEqualTo(synced)
  }

  @Test
  fun aListingFromBeforeThePairingBelongsToAnEarlierOneAndGivesNoTime() = runTest {
    val h = harness()
    // Seeded pairings are from 2026-10-01T09:00:00Z; this listing was of whatever this phone was paired with before.
    h.lastListing.value = Instant.parse("2026-09-30T18:00:00Z")
    h.seedPairing()
    h.status
    runCurrent()
    assertThat(h.status.paired.value?.serverId).isEqualTo(h.computer.serverId)
    assertThat(h.status.paired.value?.lastSync).isNull()

    val synced = h.clock.now()
    h.lastListing.value = synced
    runCurrent()
    assertThat(h.status.paired.value?.lastSync).isEqualTo(synced)
  }

  @Test
  fun afterForgettingAComputerTheNextOneWaitsForItsOwnFirstListing() = runTest {
    val h = harness()
    assertThat(h.pairNow(deskGrant)).isInstanceOf(PairingStep.Paired::class.java)
    runCurrent()
    advanceTimeBy(60_000)
    val deskSynced = h.clock.now()
    h.lastListing.value = deskSynced
    runCurrent()
    assertThat(h.status.paired.value?.lastSync).isEqualTo(deskSynced)

    assertThat(h.pairing.forget()).isEqualTo(ForgetResult.Forgotten)
    runCurrent()
    assertThat(h.status.paired.value).isNull()

    // The sync engine still remembers the desk's listing: it is not the kitchen computer's "Last synced".
    advanceTimeBy(60_000)
    assertThat(h.pairNow(kitchenGrant)).isInstanceOf(PairingStep.Paired::class.java)
    runCurrent()
    assertThat(h.status.paired.value?.serverId).isEqualTo(kitchenGrant.id)
    assertThat(h.status.paired.value?.lastSync).isNull()

    advanceTimeBy(5_000)
    val kitchenSynced = h.clock.now()
    h.lastListing.value = kitchenSynced
    runCurrent()
    assertThat(h.status.paired.value?.lastSync).isEqualTo(kitchenSynced)
  }

  @Test
  fun aSyncEngineThatCannotSayWhenItSyncedLeavesThePairingAndTheStatusAlone() = runTest {
    val h = harness()
    h.lastSyncedSource = flow { throw IllegalStateException("sync_meta unreadable") }
    h.seedPairing()
    h.status
    runCurrent()

    assertThat(h.status.paired.value?.serverId).isEqualTo(h.computer.serverId)
    assertThat(h.status.paired.value?.lastSync).isNull()
    assertThat(h.status.status.value).isEqualTo(connected)
  }

  private val pairedAt = Instant.parse("2026-10-10T09:00:00Z")
  private val desk = ServerId("srv_0123456789abcdef")
  private val pairedComputer = PairedComputer(
    serverId = desk, name = "Study desk", deviceId = DeviceId("dev_01"),
    deviceName = "Pixel 9", libraryId = LibraryId("lib_01"),
    pairedAt = pairedAt, lastSeen = null, lastSync = Instant.parse("2026-10-11T09:00:00Z"), apiVersion = 6,
    capabilities = null,
  )

  @Test
  fun aListingThatDoesNotNameItsComputerCountsFromTheMomentOfThePairingOn() {
    val computer = pairedComputer
    fun at(time: Instant) = LastListing(serverId = null, at = time)

    assertThat(computer.syncedAt(null).lastSync).isNull()
    assertThat(computer.syncedAt(at(pairedAt.minusMillis(1))).lastSync).isNull()
    assertThat(computer.syncedAt(at(pairedAt)).lastSync).isEqualTo(pairedAt)
    assertThat(computer.syncedAt(at(pairedAt.plusSeconds(90))).lastSync).isEqualTo(pairedAt.plusSeconds(90))
    assertThat(computer.syncedAt(at(pairedAt)).copy(lastSync = null)).isEqualTo(computer.copy(lastSync = null))
  }

  @Test
  fun aListingThatNamesItsComputerCountsWhenItIsThisComputersHoweverOldAndNeverWhenItIsAnothers() {
    val kitchen = ServerId("srv_fedcba9876543210")
    val beforeThePairing = pairedAt.minus(Duration.ofDays(2))
    val afterThePairing = pairedAt.plusSeconds(30)

    // "Connect again" with the same computer: its last listing, from before this pairing, is still its last sync.
    assertThat(pairedComputer.syncedAt(LastListing(desk, beforeThePairing)).lastSync).isEqualTo(beforeThePairing)
    assertThat(pairedComputer.syncedAt(LastListing(desk, afterThePairing)).lastSync).isEqualTo(afterThePairing)
    // A pass for a computer forgotten since, ending after this pairing: not this computer's sync.
    assertThat(pairedComputer.syncedAt(LastListing(kitchen, afterThePairing)).lastSync).isNull()
    assertThat(pairedComputer.syncedAt(LastListing(kitchen, beforeThePairing)).lastSync).isNull()
  }

  @Test
  fun theSyncEnginesListingsNameTheirComputerWhenSyncControllerDoes() = runTest {
    val sync = FakeSyncController()
    val synced = Instant.parse("2026-10-10T09:05:00Z")
    sync.lastSyncedFlow.value = synced

    // A sync controller that gives only the time: the listing's computer is not said.
    assertThat(sync.listings().first()).isEqualTo(LastListing(serverId = null, at = synced))
    // One that names it (CR-SYNC-LISTING): its computer and its time.
    sync.lastListingFlow.value = SyncedListing(desk, synced)
    assertThat(sync.listings().first()).isEqualTo(LastListing(serverId = desk, at = synced))
    sync.lastListingFlow.value = null
    sync.lastSyncedFlow.value = null
    assertThat(sync.listings().first()).isNull()
  }

  @Test
  fun aLatePassForAForgottenComputerIsNotTheNextComputersLastSync() = runTest {
    val h = harness()
    assertThat(h.pairNow(deskGrant)).isInstanceOf(PairingStep.Paired::class.java)
    runCurrent()
    val deskSynced = h.clock.now()
    h.listed(deskGrant.id, deskSynced)
    runCurrent()
    assertThat(h.status.paired.value?.lastSync).isEqualTo(deskSynced)

    assertThat(h.pairing.forget()).isEqualTo(ForgetResult.Forgotten)
    advanceTimeBy(60_000)
    assertThat(h.pairNow(kitchenGrant)).isInstanceOf(PairingStep.Paired::class.java)
    runCurrent()

    // A pass for the desk that began before the forget ends after the kitchen computer was paired.
    advanceTimeBy(5_000)
    h.listed(deskGrant.id, h.clock.now())
    runCurrent()
    assertThat(h.status.paired.value?.serverId).isEqualTo(kitchenGrant.id)
    assertThat(h.status.paired.value?.lastSync).isNull()

    advanceTimeBy(5_000)
    val kitchenSynced = h.clock.now()
    h.listed(kitchenGrant.id, kitchenSynced)
    runCurrent()
    assertThat(h.status.paired.value?.lastSync).isEqualTo(kitchenSynced)
  }

  @Test
  fun connectAgainWithTheSameComputerKeepsItsLastSync() = runTest {
    val h = harness()
    assertThat(h.pairNow(deskGrant)).isInstanceOf(PairingStep.Paired::class.java)
    runCurrent()
    val synced = h.clock.now()
    h.listed(deskGrant.id, synced)
    runCurrent()

    // The same computer again, after that listing.
    advanceTimeBy(60_000)
    assertThat(h.pairNow(deskGrant)).isInstanceOf(PairingStep.Paired::class.java)
    runCurrent()

    val paired = checkNotNull(h.status.paired.value)
    assertThat(paired.pairedAt).isGreaterThan(synced)
    assertThat(paired.lastSync).isEqualTo(synced)
  }
}
