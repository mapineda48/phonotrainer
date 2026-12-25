package com.mapineda48.phonotrainer.core.network

import com.mapineda48.phonotrainer.core.network.api.LinkSessions
import com.mapineda48.phonotrainer.core.network.api.PairingLinks
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentities
import com.mapineda48.phonotrainer.core.network.link.DefaultLinkSessions
import com.mapineda48.phonotrainer.core.network.link.DefaultPairingLinks
import com.mapineda48.phonotrainer.core.network.link.KeystorePhoneIdentities
import com.mapineda48.phonotrainer.core.network.link.LinkConnector
import com.mapineda48.phonotrainer.core.network.link.LinkOpener
import com.mapineda48.phonotrainer.core.network.link.LinkTimings
import com.mapineda48.phonotrainer.core.network.link.LinkTls
import dagger.Binds
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent

/**
 * The link of docs/phone-link.md, beside the stack of [NetworkModule] that it will replace: nothing of the app asks for
 * these yet.
 */
@Module
@InstallIn(SingletonComponent::class)
internal object LinkModule {
  @Provides
  fun timings(): LinkTimings = LinkTimings()

  @Provides
  fun tls(): LinkTls = LinkTls()
}

@Module
@InstallIn(SingletonComponent::class)
internal interface LinkBindings {
  @Binds
  fun phoneIdentities(impl: KeystorePhoneIdentities): PhoneIdentities

  @Binds
  fun linkSessions(impl: DefaultLinkSessions): LinkSessions

  @Binds
  fun pairingLinks(impl: DefaultPairingLinks): PairingLinks

  @Binds
  fun linkOpener(impl: LinkConnector): LinkOpener
}
