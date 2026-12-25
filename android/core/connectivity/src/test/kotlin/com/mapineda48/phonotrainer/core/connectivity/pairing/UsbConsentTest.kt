package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.connectivity.support.Harness
import com.mapineda48.phonotrainer.core.connectivity.support.pairNow
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.domain.model.UsbQuestion
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.link.ComputerPairing
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Test

/** The phone asks once whether to synchronize over USB, and makes no request until it is told (docs/phone-link.md 5.4). */
@OptIn(ExperimentalCoroutinesApi::class)
class UsbConsentTest {
  /** Paired over Wi-Fi, so nobody has said anything about USB. */
  private suspend fun TestScope.paired(): Harness = Harness(this).also {
    it.usb
    it.pairNow()
    runCurrent()
  }

  private fun TestScope.plugIn(h: Harness) {
    h.sessions.connected(TransportKind.USB)
    runCurrent()
  }

  private fun TestScope.unplug(h: Harness, forMillis: Long = UsbConsent.SAME_CABLE.toMillis() + 1) {
    h.sessions.current.value = null
    advanceTimeBy(forMillis)
    runCurrent()
  }

  @Test
  fun overWifiThereIsNothingToAsk() = runTest {
    val h = paired()
    val session = h.sessions.connected(TransportKind.WIFI)
    runCurrent()

    assertThat(h.usb.session.value).isSameInstanceAs(session)
    assertThat(h.pairing.usbQuestion.value).isNull()
  }

  @Test
  fun theFirstTimeOverUsbItAsksAndNoRequestCanBeMadeUntilTheAnswer() = runTest {
    val h = paired()
    plugIn(h)

    assertThat(h.pairing.usbQuestion.value).isEqualTo(UsbQuestion("Study", askEveryTime = false))
    assertThat(h.usb.session.value).isNull()

    h.pairing.answerUsb(synchronize = true, askEveryTime = false)
    runCurrent()
    assertThat(h.pairing.usbQuestion.value).isNull()
    assertThat(h.usb.session.value).isSameInstanceAs(h.sessions.current.value)

    unplug(h)
    plugIn(h)
    assertThat(h.pairing.usbQuestion.value).isNull()
    assertThat(h.usb.session.value).isNotNull()
  }

  @Test
  fun notNowIsAskedAgainTheNextTimeButNotWhenOnlyTheSessionChanges() = runTest {
    val h = paired()
    plugIn(h)
    h.pairing.answerUsb(synchronize = false, askEveryTime = false)
    runCurrent()
    assertThat(h.pairing.usbQuestion.value).isNull()
    assertThat(h.usb.session.value).isNull()

    unplug(h, forMillis = 5_000)
    plugIn(h)
    assertThat(h.pairing.usbQuestion.value).isNull()
    assertThat(h.usb.session.value).isNull()

    unplug(h)
    plugIn(h)
    assertThat(h.pairing.usbQuestion.value).isNotNull()
  }

  @Test
  fun askEveryTimeAsksEveryTimeWithItsBoxTicked() = runTest {
    val h = paired()
    plugIn(h)
    h.pairing.answerUsb(synchronize = true, askEveryTime = true)
    runCurrent()
    assertThat(h.usb.session.value).isNotNull()
    assertThat(h.links.value?.overUsb).isEqualTo(UsbAnswer.ASK_EVERY_TIME)

    unplug(h)
    plugIn(h)
    assertThat(h.pairing.usbQuestion.value).isEqualTo(UsbQuestion("Study", askEveryTime = true))
    assertThat(h.usb.session.value).isNull()
  }

  @Test
  fun aSessionOverWifiInBetweenIsAnotherTime() = runTest {
    val h = paired()
    plugIn(h)
    h.pairing.answerUsb(synchronize = false, askEveryTime = false)
    h.sessions.connected(TransportKind.WIFI)
    runCurrent()
    assertThat(h.usb.session.value).isNotNull()

    plugIn(h)
    assertThat(h.pairing.usbQuestion.value).isNotNull()
  }

  @Test
  fun takenBackInSettingsItHoldsAtOnceAndAsksTheNextTime() = runTest {
    val h = paired()
    plugIn(h)
    h.pairing.answerUsb(synchronize = true, askEveryTime = false)
    runCurrent()

    h.pairing.setUsbAnswer(UsbAnswer.NOT_YET)
    runCurrent()
    assertThat(h.usb.session.value).isNull()
    assertThat(h.pairing.usbQuestion.value).isNull()

    unplug(h)
    plugIn(h)
    assertThat(h.pairing.usbQuestion.value).isNotNull()
  }

  @Test
  fun anotherComputerHasToAskAgain() = runTest {
    val h = paired()
    plugIn(h)
    h.pairing.answerUsb(synchronize = true, askEveryTime = false)
    runCurrent()

    val kitchen = ComputerPairing.Grant(computerId = "44444444-4444-4444-8444-444444444444", name = "Kitchen")
    h.pairNow(kitchen)
    unplug(h)
    h.sessions.connected(TransportKind.USB, kitchen)
    runCurrent()

    assertThat(h.pairing.usbQuestion.value?.computer).isEqualTo("Kitchen")
  }

  @Test
  fun aSessionOfAnotherComputerIsNeverUsable() = runTest {
    val h = paired()
    h.sessions.connected(TransportKind.WIFI, ComputerPairing.Grant(computerId = "44444444-4444-4444-8444-444444444444"))
    runCurrent()

    assertThat(h.usb.session.value).isNull()
  }

  @Test
  fun anAnswerThatCannotBeStoredHoldsForNow() = runTest {
    val h = paired()
    plugIn(h)
    h.links.failWrites = true

    h.pairing.answerUsb(synchronize = true, askEveryTime = false)
    runCurrent()

    assertThat(h.usb.session.value).isNotNull()
    assertThat(h.links.value?.overUsb).isEqualTo(UsbAnswer.NOT_YET)
  }
}
