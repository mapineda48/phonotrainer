package com.mapineda48.phonotrainer.core.network.link

import java.time.Duration

/** The parameters of docs/phone-link.md 3.2 and 3.4 that both sides must agree on. */
internal object LinkParameters {
  /** Always this one, so that it tells an observer nothing. It is never resolved. */
  const val SERVER_NAME = "computer.invalid"
  const val PORT = 443
  const val TLS = "TLSv1.3"
  const val ALPN = "h2"

  /** The version of the link's own protocol, in `hello` and in the first step of the pairing. */
  const val PROTOCOL = 2

  const val HELLO = "/api/phone/hello"
  const val EVENTS = "/api/phone/events"
  const val PAIR_START = "/api/phone/pair/start"
  const val PAIR_FINISH = "/api/phone/pair/finish"
}

/** The timers of docs/phone-link.md 3 and 4 (tests shorten them). */
internal data class LinkTimings(
  /** TLS, from the first byte (3.2). */
  val handshake: Duration = Duration.ofSeconds(10),
  /** The answer to the first `hello`: the computer may take 10 s to learn that the session before was dead (3.5). */
  val hello: Duration = Duration.ofSeconds(15),
  /** Between two PINGs, and how long one may go unanswered (3.3). */
  val ping: Duration = Duration.ofSeconds(5),
  /** What a session that lost its place may use to finish short requests (3.5). */
  val finishing: Duration = Duration.ofSeconds(10),
  /** How long the current session has to show that it still answers, when a worse one appears (3.5). */
  val check: Duration = Duration.ofSeconds(5),
  /** Without a session, before the phone dials the remote way (3.5). */
  val beforeRemote: Duration = Duration.ofSeconds(15),
  /** The events bring a line every 15 s at least (3.4): after two that did not come, the channel is lost. */
  val eventSilence: Duration = Duration.ofSeconds(40),
  /** The person has 60 s to confirm on the computer (4.2); its answer needs a little more to arrive. */
  val confirmation: Duration = Duration.ofSeconds(75),
) {
  /** A write that moves nothing for this long is a link that is gone: the time in which a PING notices it. */
  val stuckWrite: Duration get() = ping.multipliedBy(2)
}
