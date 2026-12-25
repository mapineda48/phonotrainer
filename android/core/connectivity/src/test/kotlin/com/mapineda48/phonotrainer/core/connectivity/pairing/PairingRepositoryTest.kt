package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.connectivity.support.Harness
import com.mapineda48.phonotrainer.core.connectivity.support.PAST_THE_WAIT
import com.mapineda48.phonotrainer.core.connectivity.support.calls
import com.mapineda48.phonotrainer.core.connectivity.support.codeOnTheDesk
import com.mapineda48.phonotrainer.core.connectivity.support.pairNow
import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.ForgetResult
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ComputerClient
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import com.mapineda48.phonotrainer.core.testing.link.ComputerPairing
import com.mapineda48.phonotrainer.core.testing.link.PairingCaller
import com.mapineda48.phonotrainer.core.testing.link.SoftwareIdentity
import java.security.ProviderException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Test

/**
 * Pairing as the person lives it (docs/phone-link.md 4.2, 3.6), with a computer that makes its own calculations
 * ([ComputerPairing]) and a virtual clock: what each step says, what is stored, and that every way out leaves nothing.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class PairingRepositoryTest {
  private val computers = mutableListOf<FakeComputer>()

  @After
  fun closeComputers() = computers.forEach { it.close() }

  private fun TestScope.harness(client: ((ComputerClient) -> ComputerClient)? = null) =
    Harness(this, listOf(FakeComputer().also { computers += it }), clientOverride = client)

  /** A pairing in progress, and what it has said. */
  private class Watched(val steps: MutableList<PairingStep>, val job: Job) {
    val last: PairingStep get() = steps.last()
    val digits: String get() = steps.filterIsInstance<PairingStep.Comparing>().single().digits
  }

  private fun TestScope.pairing(h: Harness, code: String, name: String = "Pixel 9"): Watched {
    val steps = mutableListOf<PairingStep>()
    return Watched(steps, launch { h.pairing.pair(code, name).collect { steps += it } }).also { runCurrent() }
  }

  /** Neither a computer, nor its key, nor a connection, nor an open door. */
  private fun Harness.assertNothingIsLeft() {
    assertThat(links.value).isNull()
    assertThat(identities.kept).isEmpty()
    assertThat(pairingLinks.open).isEmpty()
    assertThat(calls.listening.value).isEmpty()
  }

  private fun failed(reason: PairingFailure, again: Boolean = false) = PairingStep.Failed(reason, sameCodeMayServe = again)

  /** Found on a device: with the steps collected on the main thread, the pairing broke as soon as it closed its link. */
  @Test
  fun theLinkIsNeverUsedWhereTheStepsAreCollected() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk)

    val watched = pairing(h, desk.scanned)

    assertThat(watched.last).isInstanceOf(PairingStep.Paired::class.java)
    assertThat(h.pairingLinks.usedOn).containsExactly(h.io)
  }

  // --- the code was scanned -------------------------------------------------------------------------------------------

  @Test
  fun aScannedCodeShowsTheComputersDigitsAsksNothingHereAndStoresTheComputer() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk)

    val watched = pairing(h, desk.scanned)

    assertThat(watched.steps.dropLast(1)).containsExactly(
      PairingStep.Listening, PairingStep.Checking,
      PairingStep.Comparing(desk.asked.single().digits, LinkWay.WIFI, asksHere = false),
    ).inOrder()
    val computer = (watched.last as PairingStep.Paired).computer
    assertThat(computer.name).isEqualTo("Study")
    assertThat(computer.deviceName).isEqualTo("Pixel 9")
    assertThat(computer.outdated).isFalse()

    val stored = checkNotNull(h.links.value)
    assertThat(stored.computerPin).isEqualTo(desk.pin)
    assertThat(stored.overUsb).isEqualTo(UsbAnswer.NOT_YET)
    assertThat(h.links.discoveryKey()).isEqualTo(ComputerPairing.Grant().discoveryKey)
    // The key the computer stored is the one this phone kept.
    assertThat(h.identities.kept.keys).containsExactly(stored.keyAlias)
    assertThat(desk.paired).isEqualTo(h.identities.kept.getValue(stored.keyAlias).pin)
    assertThat(h.syncTrigger.reasons).contains(SyncReason.PAIRED)
    assertThat(h.pairingLinks.open).isEmpty()
    assertThat(h.calls.listening.value).isEmpty()
  }

  @Test
  fun pairingOverUsbAnswersTheUsbQuestion() = runTest {
    val h = harness()

    val end = h.pairNow(over = TransportKind.USB)

    assertThat((end as PairingStep.Paired).computer.overUsb).isEqualTo(UsbAnswer.YES)
    h.sessions.connected(TransportKind.USB)
    runCurrent()
    assertThat(h.pairing.usbQuestion.value).isNull()
  }

  @Test
  fun aComputerWithAnotherKeyThanTheQrCodeSaysIsAnotherComputer() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(ComputerPairing(SoftwareIdentity.create("somebody").pin, desk.secret))

    assertThat(pairing(h, desk.scanned).last).isEqualTo(failed(PairingFailure.ANOTHER_COMPUTER))
    h.assertNothingIsLeft()
  }

  // --- the code was typed ---------------------------------------------------------------------------------------------

  @Test
  fun aTypedCodeIsStoredOnlyWithTheComputersYesAndTheOneHere() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    val caller = h.calls(desk) { confirms = CompletableDeferred() }

    val watched = pairing(h, desk.typed.lowercase())
    assertThat((watched.last as PairingStep.Comparing).asksHere).isTrue()

    h.pairing.answerDigits(watched.digits, same = true)
    runCurrent()
    assertThat(h.links.value).isNull()

    caller.confirms.complete(Unit)
    runCurrent()
    assertThat(watched.last).isInstanceOf(PairingStep.Paired::class.java)
    assertThat(desk.asked.single().digits).isEqualTo(watched.digits)
    assertThat(h.links.value?.computerPin).isEqualTo(desk.pin)
  }

  @Test
  fun aTypedCodeThatTheComputerGrantedWaitsForTheYesHere() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk)

    val watched = pairing(h, desk.typed)
    assertThat(watched.last).isInstanceOf(PairingStep.Comparing::class.java)
    assertThat(h.links.value).isNull()

    h.pairing.answerDigits(watched.digits, same = true)
    runCurrent()
    assertThat(watched.last).isInstanceOf(PairingStep.Paired::class.java)
  }

  /**
   * Somebody photographed the typed code: their computer knows it, so its proof is valid and it grants what it likes.
   * The one on the desk sees nothing, and only the person can tell (docs/phone-link.md 4.1, point 3).
   */
  @Test
  fun aComputerThatKnowsATypedCodeButIsNotTheOneOnTheDeskIsNotStoredWithoutAYes() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    val impostor = ComputerPairing(SoftwareIdentity.create("impostor").pin, desk.secret)
    h.calls(impostor)

    val watched = pairing(h, desk.typed)

    // The impostor has already said yes to everything, and the phone still waits.
    assertThat(impostor.paired).isNotNull()
    assertThat(desk.asked).isEmpty()
    assertThat((watched.last as PairingStep.Comparing).asksHere).isTrue()
    assertThat(h.links.value).isNull()

    // The computer on the desk shows no digits.
    h.pairing.answerDigits(watched.digits, same = false)
    runCurrent()

    assertThat(watched.last).isEqualTo(failed(PairingFailure.DIGITS_DIFFER))
    h.assertNothingIsLeft()
    assertThat(h.status.paired.value).isNull()
  }

  @Test
  fun withoutAnAnswerHereNothingIsKeptAMinuteAfterTheComputersGrant() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk)
    val watched = pairing(h, desk.typed)

    advanceTimeBy(59_000)
    runCurrent()
    assertThat(watched.last).isInstanceOf(PairingStep.Comparing::class.java)
    advanceTimeBy(2_000)
    runCurrent()

    assertThat(watched.last).isEqualTo(failed(PairingFailure.NOT_CONFIRMED_HERE))
    h.assertNothingIsLeft()
    // Too late.
    h.pairing.answerDigits(watched.digits, same = true)
    runCurrent()
    assertThat(h.links.value).isNull()
  }

  @Test
  fun aNoHereDoesNotWaitForTheComputer() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk) { confirms = CompletableDeferred() }
    val watched = pairing(h, desk.typed)

    h.pairing.answerDigits(watched.digits, same = false)
    runCurrent()

    assertThat(watched.last).isEqualTo(failed(PairingFailure.DIGITS_DIFFER))
    h.assertNothingIsLeft()
  }

  @Test
  fun anAnswerForOtherDigitsIsNoAnswer() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk)
    val watched = pairing(h, desk.typed)

    h.pairing.answerDigits(if (watched.digits == "000000") "000001" else "000000", same = true)
    runCurrent()

    assertThat(watched.last).isInstanceOf(PairingStep.Comparing::class.java)
    watched.job.cancel()
    runCurrent()
    h.assertNothingIsLeft()
  }

  // --- a code serves once ---------------------------------------------------------------------------------------------

  @Test
  fun onceThePhoneSentItsProofThatCodeIsUsedWhateverTheAnswer() = runTest {
    val ends: List<Pair<PairingFailure, (ComputerPairing, PairingCaller) -> Unit>> = listOf(
      PairingFailure.NOT_CONFIRMED to { desk, _ -> desk.person = { false } },
      PairingFailure.CUT_OFF to { _, caller -> caller.cutAtTheEnd = true },
    )
    for ((reason, change) in ends) {
      val h = harness()
      val desk = codeOnTheDesk()
      h.calls(desk) { change(desk, this) }
      assertThat(pairing(h, desk.scanned).last).isEqualTo(failed(reason))

      // The computer would have it again, and calls: the phone neither listens nor shows its proof.
      desk.refuses = null
      val asked = desk.asked.size
      h.calls(desk)
      val again = pairing(h, desk.typed)

      assertThat(again.steps).containsExactly(failed(PairingFailure.CODE_USED))
      assertThat(desk.asked).hasSize(asked)
      h.assertNothingIsLeft()
    }
  }

  @Test
  fun leavingWhileTheComputerIsAskedAlsoUsesTheCode() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk) { confirms = CompletableDeferred() }
    val watched = pairing(h, desk.scanned)
    assertThat(watched.last).isInstanceOf(PairingStep.Comparing::class.java)

    watched.job.cancel()
    runCurrent()
    h.assertNothingIsLeft()

    assertThat(pairing(h, desk.scanned).steps).containsExactly(failed(PairingFailure.CODE_USED))
  }

  @Test
  fun beforeThatTheSameCodeServesAgain() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    val watched = pairing(h, desk.scanned)
    advanceTimeBy(PAST_THE_WAIT)
    runCurrent()
    assertThat(watched.last).isEqualTo(failed(PairingFailure.NOTHING_CALLED, again = true))
    h.assertNothingIsLeft()

    h.calls(desk)
    assertThat(pairing(h, desk.scanned).last).isInstanceOf(PairingStep.Paired::class.java)
  }

  // --- the other ways out ---------------------------------------------------------------------------------------------

  @Test
  fun whatIsNotACodeIsSaidAtOnceAndMakesNoKey() = runTest {
    val h = harness()

    val steps = pairing(h, "https://example.org/menu").steps

    assertThat(steps).containsExactly(failed(PairingFailure.NOT_A_CODE))
    h.assertNothingIsLeft()
    // The first key of this phone is still to be made.
    assertThat(h.identities.create().alias).isEqualTo("phone_1")
  }

  @Test
  fun eachRefusalOfTheComputerIsTold() = runTest {
    val refusals = mapOf(
      "code_invalid" to failed(PairingFailure.WRONG_CODE),
      "code_used" to failed(PairingFailure.CODE_USED),
      "code_expired" to failed(PairingFailure.CODE_EXPIRED),
      "code_locked" to failed(PairingFailure.TOO_MANY_TRIES),
      "invalid_request" to failed(PairingFailure.INCOMPATIBLE),
      "server_error" to failed(PairingFailure.COMPUTER_FAILED, again = true),
    )
    for ((code, end) in refusals) {
      val h = harness()
      val desk = codeOnTheDesk().apply { refuses = code }
      h.calls(desk)

      assertThat(pairing(h, desk.scanned).last).isEqualTo(end)
      h.assertNothingIsLeft()
    }
  }

  @Test
  fun aComputerThatDoesNotProveItKnowsTheCodeIsShownNoDigitsNorName() = runTest {
    val h = harness()
    val desk = codeOnTheDesk().apply { guesses = true }
    h.calls(desk)

    val watched = pairing(h, desk.typed)

    assertThat(watched.steps)
      .containsExactly(PairingStep.Listening, PairingStep.Checking, failed(PairingFailure.WRONG_CODE)).inOrder()
    assertThat(desk.asked).isEmpty()
    h.assertNothingIsLeft()
  }

  @Test
  fun aCallThatComesToNothingIsFollowedByAnother() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls.call(desk.probeKey, PairingCaller(desk, hangsUp = LinkFailure.HUNG_UP))
    val watched = pairing(h, desk.scanned)
    assertThat(watched.last).isEqualTo(PairingStep.Listening)

    h.calls(desk)
    runCurrent()

    assertThat(watched.last).isInstanceOf(PairingStep.Paired::class.java)
  }

  @Test
  fun callsThatOnlyHangUpAreNotSilence() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls.call(desk.probeKey, PairingCaller(desk, hangsUp = LinkFailure.HUNG_UP))
    val watched = pairing(h, desk.scanned)

    advanceTimeBy(PAST_THE_WAIT)
    runCurrent()

    assertThat(watched.last).isEqualTo(failed(PairingFailure.CUT_OFF, again = true))
    h.assertNothingIsLeft()
  }

  @Test
  fun nobodyPairsFromAfar() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk, TransportKind.REMOTE)
    val watched = pairing(h, desk.scanned)

    advanceTimeBy(PAST_THE_WAIT)
    runCurrent()

    assertThat(watched.last).isEqualTo(failed(PairingFailure.NOTHING_CALLED, again = true))
    assertThat(desk.asked).isEmpty()
  }

  @Test
  fun aDoorThatCannotOpenIsThePhonesFault() = runTest {
    val h = harness()
    h.calls.broken = true

    assertThat(pairing(h, codeOnTheDesk().scanned).last).isEqualTo(failed(PairingFailure.PHONE_FAILED, again = true))
    h.assertNothingIsLeft()
  }

  @Test
  fun aPhoneThatCannotStoreItKeepsNothing() = runTest {
    val faults: List<Harness.() -> Unit> = listOf(
      { links.failWrites = true },
      { links.sealing = { throw ProviderException("the keystore was wiped") } },
    )
    for (fault in faults) {
      val h = harness()
      h.fault()

      assertThat(h.pairNow()).isEqualTo(failed(PairingFailure.PHONE_FAILED))
      h.assertNothingIsLeft()
    }
  }

  // --- the name -------------------------------------------------------------------------------------------------------

  @Test
  fun theNameSentIsOneTheComputerTakesAndTheOneThatIsStored() = runTest {
    val h = harness()
    val desk = codeOnTheDesk()
    h.calls(desk)

    pairing(h, desk.scanned, name = "482 913")

    assertThat(desk.asked.single().name).isEqualTo("Pixel 9 Pro")
    assertThat(h.links.value?.deviceName).isEqualTo("Pixel 9 Pro")
  }

  // --- in the place of another pairing --------------------------------------------------------------------------------

  @Test
  fun aNewComputerTakesThePlaceOfTheOneBeforeAndItsKeyIsDeleted() = runTest {
    val h = harness()
    h.pairNow()
    val before = checkNotNull(h.links.value)
    h.sessions.connected(TransportKind.WIFI)
    runCurrent()

    h.pairNow(ComputerPairing.Grant(computerId = "44444444-4444-4444-8444-444444444444", name = "Kitchen"))
    runCurrent()

    val now = checkNotNull(h.links.value)
    assertThat(now.name).isEqualTo("Kitchen")
    assertThat(h.identities.kept.keys).containsExactly(now.keyAlias)
    assertThat(now.keyAlias).isNotEqualTo(before.keyAlias)
    assertThat(h.sessions.current.value).isNull()
    assertThat(h.status.status.value).isEqualTo(ComputerStatus.Waiting("Kitchen", null))
  }

  @Test
  fun aPairingThatFailsLeavesTheOneBeforeAsItWas() = runTest {
    val h = harness()
    h.pairNow()
    val before = h.links.value
    val desk = codeOnTheDesk().apply { person = { false } }
    h.calls(desk)

    assertThat(pairing(h, desk.scanned).last).isEqualTo(failed(PairingFailure.NOT_CONFIRMED))

    assertThat(h.links.value).isEqualTo(before)
    assertThat(h.identities.kept.keys).containsExactly(before?.keyAlias)
  }

  @Test
  fun aPairingWithTheOldApplicationIsReplacedAndTheClipsGoToTheNewComputer() = runTest {
    val h = harness()
    h.seedPairing()
    h.status
    runCurrent()
    assertThat(h.status.paired.value?.outdated).isTrue()

    val end = h.pairNow()
    runCurrent()

    assertThat((end as PairingStep.Paired).computer.outdated).isFalse()
    assertThat(h.store.value).isNull()
    assertThat(h.peers.current.value).isNull()
    assertThat(h.work.cancelled).isEqualTo(1)
    assertThat(h.status.paired.value?.outdated).isFalse()
    // By the library, not by the computer: the two applications name the same computer differently.
    val grant = ComputerPairing.Grant()
    assertThat(h.cleanup.handed).containsExactly(ServerId(grant.computerId) to LibraryId(grant.libraryId))
    assertThat(h.cleanup.forgotten).isEmpty()
    assertThat(h.links.value?.settled).isTrue()
  }

  @Test
  fun whatTheProcessCouldNotFinishIsFinishedWhenItStarts() = runTest {
    val first = harness()
    first.cleanup.fails = true
    first.pairNow()
    assertThat(first.links.value?.settled).isFalse()

    // The next process: the pairing is there, with a key that a cut pairing left, and the clips not handed over.
    val h = harness()
    h.links.link.value = first.links.value
    h.identities.kept.putAll(first.identities.kept)
    h.identities.kept["left"] = SoftwareIdentity.create("left")
    h.pairing
    runCurrent()

    assertThat(h.identities.kept.keys).containsExactly(first.links.value?.keyAlias)
    assertThat(h.cleanup.handed).hasSize(1)
    assertThat(h.links.value?.settled).isTrue()
  }

  // --- forgetting -----------------------------------------------------------------------------------------------------

  @Test
  fun forgettingDeletesThePairingItsKeyAndTheSession() = runTest {
    val h = harness()
    h.pairNow()
    h.sessions.connected(TransportKind.WIFI)
    runCurrent()

    assertThat(h.pairing.forget()).isEqualTo(ForgetResult.Forgotten)
    runCurrent()

    assertThat(h.links.value).isNull()
    assertThat(h.identities.kept).isEmpty()
    assertThat(h.sessions.current.value).isNull()
    assertThat(h.cleanup.forgotten).containsExactly(ServerId(ComputerPairing.Grant().computerId))
    assertThat(h.work.cancelled).isEqualTo(1)
    assertThat(h.status.status.value).isEqualTo(ComputerStatus.NotConnected)
    assertThat(h.status.paired.value).isNull()
    // It closes the session, which Android forbids on the main thread, where the screen asks for this.
    assertThat(h.links.clearedOn).isEqualTo(h.io)
  }

  @Test
  fun aForgetThatCannotRemoveThePairingSaysSoAndKeepsIt() = runTest {
    val h = harness()
    h.pairNow()
    h.links.failWrites = true

    assertThat(h.pairing.forget()).isEqualTo(ForgetResult.Failed(AppError.Storage.Io))

    assertThat(h.identities.kept.keys).containsExactly(h.links.value?.keyAlias)
    assertThat(h.cleanup.forgotten).isEmpty()
  }

  @Test
  fun anOldComputerIsToldWhileItIsConnected() = runTest {
    val h = harness()
    val phone = h.seedPairing()
    h.status
    runCurrent()

    assertThat(h.pairing.forget()).isEqualTo(ForgetResult.Forgotten)
    runCurrent()

    assertThat(h.computer.requests.map { "${it.method} ${it.path}" }).contains("DELETE /api/phone/devices/self")
    assertThat(h.computer.pairedDevices.single { it.deviceId == phone.deviceId }.revoked).isTrue()
    assertThat(h.store.value).isNull()
    assertThat(h.cleanup.forgotten).containsExactly(h.computer.serverId)
    assertThat(h.peers.current.value).isNull()
    assertThat(h.status.status.value).isEqualTo(ComputerStatus.NotConnected)
  }

  @Test
  fun anOldComputerThatIsNotConnectedIsNeverTold() = runTest {
    val h = harness()
    h.seedPairing()
    h.monitor.state.value = FakeNetworkMonitor.offline()
    h.status
    runCurrent()

    assertThat(h.pairing.forget()).isEqualTo(ForgetResult.Forgotten)
    h.monitor.state.value = FakeNetworkMonitor.wifi()
    runCurrent()

    assertThat(h.computer.requests.none { it.method == "DELETE" }).isTrue()
    assertThat(h.store.value).isNull()
  }

  @Test
  fun anOldComputerThatDoesNotAnswerIsGivenUpAfterFiveSeconds() = runTest {
    val h = harness(client = { real ->
      object : ComputerClient by real {
        override suspend fun unpairSelf(): ApiResult<Unit> = awaitCancellation()
      }
    })
    h.seedPairing()
    h.status
    runCurrent()
    val started = currentTime

    assertThat(h.pairing.forget()).isEqualTo(ForgetResult.Forgotten)
    assertThat(currentTime - started).isEqualTo(5_000L)
    assertThat(h.store.value).isNull()
  }
}
