package com.mapineda48.phonotrainer.core.connectivity.door

import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.connectivity.platform.AndroidNetworkPaths
import com.mapineda48.phonotrainer.core.connectivity.platform.AndroidUsbTethering
import com.mapineda48.phonotrainer.core.connectivity.platform.BroadcastLocks
import com.mapineda48.phonotrainer.core.connectivity.platform.DefaultNetworkMobileData
import com.mapineda48.phonotrainer.core.connectivity.platform.MobileData
import com.mapineda48.phonotrainer.core.connectivity.platform.UsbTethering
import com.mapineda48.phonotrainer.core.connectivity.platform.WifiBroadcastLocks
import com.mapineda48.phonotrainer.core.domain.api.PhoneDoor
import com.mapineda48.phonotrainer.core.network.api.IncomingCalls
import dagger.Binds
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import kotlinx.coroutines.CoroutineDispatcher

/** The phone's door and what the platform puts behind it. */
@Module
@InstallIn(SingletonComponent::class)
internal interface DoorModule {
  @Binds
  fun incomingCalls(impl: PhoneDoorway): IncomingCalls

  @Binds
  fun phoneDoor(impl: PhoneDoorStatus): PhoneDoor

  @Binds
  fun usbTethering(impl: AndroidUsbTethering): UsbTethering

  @Binds
  fun broadcastLocks(impl: WifiBroadcastLocks): BroadcastLocks

  @Binds
  fun mobileData(impl: DefaultNetworkMobileData): MobileData

  companion object {
    @Provides
    fun sockets(paths: AndroidNetworkPaths, @IoDispatcher io: CoroutineDispatcher): DoorSockets =
      SystemDoorSockets(paths, io)
  }
}
