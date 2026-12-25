package com.mapineda48.phonotrainer.core.network.support

import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.LinkOffer
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import com.mapineda48.phonotrainer.core.network.channel.LineJobChannel
import com.mapineda48.phonotrainer.core.network.http.NetworkTimeouts
import com.mapineda48.phonotrainer.core.network.link.CarriedSession
import com.mapineda48.phonotrainer.core.network.link.DefaultLinkSessions
import com.mapineda48.phonotrainer.core.network.link.DefaultPairingLinks
import com.mapineda48.phonotrainer.core.network.link.LinkConnector
import com.mapineda48.phonotrainer.core.network.link.LinkTimings
import com.mapineda48.phonotrainer.core.network.link.LinkTls
import com.mapineda48.phonotrainer.core.network.link.SecureStreams
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import com.mapineda48.phonotrainer.core.testing.link.SoftwareIdentity
import java.io.Closeable
import java.security.Provider
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeout
import org.conscrypt.Conscrypt

/** The TLS libraries the link is tested with: the one of the JDK, and the one that Android ships. */
internal enum class TlsLibrary(private val make: () -> Provider?) {
  JDK({ null }),
  CONSCRYPT({ Conscrypt.newProvider() }),
  ;

  val provider: Provider? by lazy { make() }
}

/** The phone's side of the link as the app assembles it, with an ordinary key and the [timings] a test wants. */
internal class LinkStack(library: TlsLibrary = TlsLibrary.CONSCRYPT, timings: LinkTimings = LinkTimings()) : Closeable {
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
  private val timeouts = NetworkTimeouts()

  val phone: PhoneIdentity = SoftwareIdentity.create("phone")
  val streams = SecureStreams(LinkTls(library.provider), timings, Dispatchers.IO)
  val connector = LinkConnector(streams, timeouts, timings, PhonoLog.NONE)
  val sessions = DefaultLinkSessions(connector, timings, scope, Dispatchers.IO, PhonoLog.NONE)
  val pairing = DefaultPairingLinks(streams, timeouts, timings, PhonoLog.NONE)
  val channel = LineJobChannel(sessions, Dispatchers.IO, PhonoLog.NONE)

  /** What the phone keeps after pairing with [computer]; the computer knows the phone from now on. */
  fun pairedWith(computer: LinkComputer): LinkedComputer {
    computer.knownPhones += phone.pin
    return LinkedComputer(ServerId(computer.computerId), computer.identity.pin, phone)
  }

  /** A session with [computer] over [transport], which is the current one. */
  suspend fun connect(computer: LinkComputer, transport: LinkTransport): CarriedSession {
    val offer = sessions.connect(transport, pairedWith(computer))
    check(offer is LinkOffer.Current) { "no session: $offer" }
    return offer.session as CarriedSession
  }

  override fun close() {
    sessions.close()
    scope.cancel()
  }
}

/** Waits until this session is in [state]. */
internal suspend fun CarriedSession.awaitState(state: LinkState, withinMs: Long = 5_000) {
  withTimeout(withinMs) { this@awaitState.state.first { it == state } }
}
