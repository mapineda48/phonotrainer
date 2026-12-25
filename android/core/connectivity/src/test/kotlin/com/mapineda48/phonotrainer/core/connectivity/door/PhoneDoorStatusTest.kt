package com.mapineda48.phonotrainer.core.connectivity.door

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.platform.MobileData
import com.mapineda48.phonotrainer.core.domain.model.PhoneDoorState
import com.mapineda48.phonotrainer.core.testing.TestClock
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Test

/** What the screens may say about the door, and about the mobile data that a cable may be giving away. */
@OptIn(ExperimentalCoroutinesApi::class)
class PhoneDoorStatusTest {
  private val monitor = FakeNetworkMonitor()
  private val tethering = FakeTethering()
  private val mobile = object : MobileData {
    override val inUse = MutableStateFlow(false)
  }

  @Test
  fun theStateFollowsTheDoorsTheCableAndTheMobileData() = runTest {
    val doorway = PhoneDoorway(
      monitor, tethering, FakeSockets(), CountedLocks(), TestClock(), backgroundScope,
      StandardTestDispatcher(testScheduler), testScheduler.timeSource, PhonoLog.NONE,
    )
    val status = PhoneDoorStatus(doorway, tethering, mobile, backgroundScope)
    backgroundScope.launch { status.state.collect {} }
    runCurrent()
    assertThat(status.state.value).isEqualTo(PhoneDoorState())

    // With nobody listening, the screen that asks for the cable still knows when it is there.
    tethering.network.value = UsbNetwork(address("198.51.100.1"), 24)
    runCurrent()
    assertThat(status.state.value).isEqualTo(PhoneDoorState(usbNetwork = true))

    val listening = launch { doorway.listen(listOf(keyOf("desk"))).collect {} }
    mobile.inUse.value = true
    runCurrent()
    assertThat(status.state.value)
      .isEqualTo(PhoneDoorState(wifiOpen = true, usbOpen = true, usbNetwork = true, mobileDataShared = true))

    // Mobile data is nobody else's business once the cable is out.
    tethering.network.value = null
    runCurrent()
    assertThat(status.state.value).isEqualTo(PhoneDoorState(wifiOpen = true))
    listening.cancel()
  }
}
