package com.mapineda48.phonotrainer.core.connectivity.status

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.connectivity.support.Harness
import com.mapineda48.phonotrainer.core.connectivity.support.pairNow
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.link.ComputerPairing
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Test

/** What the phone says of a computer it is paired with over the link: there is a session, or it waits to be called. */
@OptIn(ExperimentalCoroutinesApi::class)
class LinkStatusTest {
  @Test
  fun itIsConnectedWhileThereIsASessionAndWaitsOtherwise() = runTest {
    val h = Harness(this)
    h.pairNow()
    runCurrent()
    assertThat(h.status.status.value).isEqualTo(ComputerStatus.Waiting("Study", null))

    for ((kind, way) in mapOf(
      TransportKind.USB to LinkWay.USB, TransportKind.WIFI to LinkWay.WIFI, TransportKind.REMOTE to LinkWay.AWAY,
    )) {
      h.sessions.connected(kind)
      runCurrent()
      assertThat(h.status.status.value)
        .isEqualTo(ComputerStatus.Connected("Study", analyzing = 0, inLine = 0, lowOnSpace = false, over = way))
    }
  }

  @Test
  fun lastSeenIsWhenTheSessionEnded() = runTest {
    val h = Harness(this)
    h.pairNow()
    h.sessions.connected(TransportKind.WIFI)
    runCurrent()
    val began = h.clock.now()
    assertThat(h.links.value?.lastSeen).isEqualTo(began)
    assertThat(h.status.diagnostics.value.apiVersion).isEqualTo(2)

    advanceTimeBy(600_000)
    h.sessions.close()
    runCurrent()

    assertThat(h.status.status.value).isEqualTo(ComputerStatus.Waiting("Study", began.plusSeconds(600)))
  }

  @Test
  fun aSessionOfAnotherComputerIsNotThisOnes() = runTest {
    val h = Harness(this)
    h.pairNow()
    h.sessions.connected(TransportKind.WIFI, ComputerPairing.Grant(computerId = "44444444-4444-4444-8444-444444444444"))
    runCurrent()

    assertThat(h.status.status.value).isInstanceOf(ComputerStatus.Waiting::class.java)
  }

  @Test
  fun thePhoneNeverLooksForAComputerThatCalls() = runTest {
    val h = Harness(this)
    h.pairNow()
    runCurrent()
    advanceTimeBy(3_600_000)

    assertThat(h.status.checkNow()).isEqualTo(ComputerStatus.Waiting("Study", null))
    assertThat(h.computer.requests).isEmpty()
    assertThat(h.guarded.refused).isEmpty()
  }

  @Test
  fun theNameIsShownWithoutWhatCannotBeSeen() = runTest {
    val h = Harness(this)
    h.pairNow(ComputerPairing.Grant(name = "Study\ndesk\u202e " + "x".repeat(200)))
    runCurrent()

    val shown = checkNotNull(h.status.paired.value).name
    assertThat(shown).startsWith("Study desk xxx")
    assertThat(shown.length).isAtMost(60)
    assertThat((h.status.status.value as ComputerStatus.Waiting).name).isEqualTo(shown)
  }
}
