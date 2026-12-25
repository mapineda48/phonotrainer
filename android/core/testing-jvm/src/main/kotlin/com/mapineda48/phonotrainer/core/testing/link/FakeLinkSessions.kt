package com.mapineda48.phonotrainer.core.testing.link

import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.remote.Capabilities
import com.mapineda48.phonotrainer.core.network.api.LinkHello
import com.mapineda48.phonotrainer.core.network.api.LinkOffer
import com.mapineda48.phonotrainer.core.network.api.LinkSession
import com.mapineda48.phonotrainer.core.network.api.LinkSessions
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.MutableStateFlow

/** A session that says it is there. */
class FakeLinkSession(override val transport: TransportKind, override val hello: LinkHello) : LinkSession {
  override val state = MutableStateFlow(LinkState.OPEN)

  override fun close() {
    state.value = LinkState.CLOSED
  }
}

/** [LinkSessions] whose [current] session is the one a test puts there. */
class FakeLinkSessions : LinkSessions {
  override val current = MutableStateFlow<LinkSession?>(null)

  var closes = 0
    private set

  /** The computer that a pairing [grant]ed is connected over [transport]. */
  fun connected(transport: TransportKind, grant: ComputerPairing.Grant = ComputerPairing.Grant()): FakeLinkSession {
    val hello = LinkHello(
      apiVersion = 2, ServerId(grant.computerId), LibraryId(grant.libraryId), DeviceId(grant.deviceId), grant.name,
      transport, CAPABILITIES,
    )
    return FakeLinkSession(transport, hello).also { current.value = it }
  }

  override suspend fun connect(transport: LinkTransport, computer: LinkedComputer): LinkOffer =
    error("A test sets the session itself.")

  override suspend fun awaitRemoteTurn(): Unit = awaitCancellation()

  override fun close() {
    closes++
    current.value?.close()
    current.value = null
  }

  private companion object {
    val CAPABILITIES = Capabilities(
      linkDownloads = true, downloaderVersion = null, dialogueSeparation = false, renditions = false, phoneVideo = false,
      resumableUploads = true, recordCompare = false, maxUploadBytes = 1L shl 30, maxChunkBytes = 8L shl 20,
      maxLinkDurationS = 3_600, freeBytes = 1L shl 36,
    )
  }
}
