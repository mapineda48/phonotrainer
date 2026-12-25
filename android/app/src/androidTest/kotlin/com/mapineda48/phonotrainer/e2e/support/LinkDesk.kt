package com.mapineda48.phonotrainer.e2e.support

import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.link.ComputerPairing
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.FakeIncomingCalls
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import com.mapineda48.phonotrainer.e2e.di.FakeComputers
import javax.inject.Inject
import javax.inject.Singleton

/**
 * The computer on the desk as the link has it (docs/phone-link.md 4): it shows a code and calls the phone, over real TLS
 * on the loopback and with the phone's real key. Until synchronization moves to the link, the clips of a test still come
 * from `FakeComputer`, through [TestSeeder].
 */
@Singleton
class LinkDesk @Inject constructor(private val calls: FakeIncomingCalls) {
  /** Started when a test first uses it. */
  val computer: LinkComputer by lazy { LinkComputer().also(FakeComputers::register) }

  /** "Connect a phone": it shows a code, and calls the phone that listens with it, once, over [kind]. */
  fun connectAPhone(kind: TransportKind = TransportKind.WIFI): ComputerPairing = computer.showCode().also { code ->
    calls.call(code.probeKey, DialedTransport(computer, kind))
  }
}
