package com.mapineda48.phonotrainer.core.connectivity.door

import com.mapineda48.phonotrainer.core.common.di.ApplicationScope
import com.mapineda48.phonotrainer.core.connectivity.platform.MobileData
import com.mapineda48.phonotrainer.core.connectivity.platform.UsbTethering
import com.mapineda48.phonotrainer.core.domain.api.PhoneDoor
import com.mapineda48.phonotrainer.core.domain.model.PhoneDoorState
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import javax.inject.Inject
import javax.inject.Singleton
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn

/** [PhoneDoor] of the doors that [PhoneDoorway] opens. It asks the system nothing while no screen looks. */
@Singleton
internal class PhoneDoorStatus @Inject constructor(
  doorway: PhoneDoorway,
  tethering: UsbTethering,
  mobileData: MobileData,
  @ApplicationScope scope: CoroutineScope,
) : PhoneDoor {
  override val state: StateFlow<PhoneDoorState> =
    combine(doorway.open, tethering.network, mobileData.inUse) { open, usb, mobile ->
      PhoneDoorState(
        wifiOpen = open.any { it.kind == TransportKind.WIFI },
        usbOpen = open.any { it.kind == TransportKind.USB },
        usbNetwork = usb != null,
        mobileDataShared = usb != null && mobile,
      )
    }.stateIn(scope, SharingStarted.WhileSubscribed(LINGER.inWholeMilliseconds), PhoneDoorState())

  private companion object {
    /** Longer than a rotation of the screen takes. */
    val LINGER = 5.seconds
  }
}
