package com.mapineda48.phonotrainer.core.network.link

import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkHello
import com.mapineda48.phonotrainer.core.network.api.LinkSession
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.dto.ComputerJson
import com.mapineda48.phonotrainer.core.network.dto.LinkHelloDto
import com.mapineda48.phonotrainer.core.network.dto.toHello
import com.mapineda48.phonotrainer.core.network.http.HttpDebugLog
import com.mapineda48.phonotrainer.core.network.http.LinkHttp
import com.mapineda48.phonotrainer.core.network.http.MalformedAnswerException
import com.mapineda48.phonotrainer.core.network.http.NetworkTimeouts
import com.mapineda48.phonotrainer.core.network.http.await
import com.mapineda48.phonotrainer.core.network.http.exchange
import java.io.IOException
import java.time.Duration
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.flow.StateFlow
import okhttp3.HttpUrl

/** A session as this module uses it: with its HTTP client, and what the rules of 3.5 ask of it. */
internal interface CarriedSession : LinkSession {
  /** What requests are made with. */
  val http: LinkHttp

  /** Another session took its place: no new requests. */
  fun retire()

  /** Lets what is running finish, for as long as a session that lost its place may, and closes. */
  suspend fun finish()

  /** Whether the computer still answers on it. */
  suspend fun answers(): Boolean
}

internal sealed interface LinkAttempt {
  class Opened(val session: CarriedSession) : LinkAttempt

  data class Failed(val reason: LinkFailure) : LinkAttempt
}

/** Opens sessions; [DefaultLinkSessions] decides what becomes of them. */
internal fun interface LinkOpener {
  suspend fun open(transport: LinkTransport, computer: LinkedComputer): LinkAttempt
}

/**
 * Opens a session with a paired computer, step by step as in docs/phone-link.md 3.3: a stream, TLS with both keys, and
 * `hello` alone, whose `computer_id` must be the paired one.
 */
@Singleton
internal class LinkConnector @Inject constructor(
  private val streams: SecureStreams,
  private val timeouts: NetworkTimeouts,
  private val timings: LinkTimings,
  private val log: PhonoLog,
) : LinkOpener {
  override suspend fun open(transport: LinkTransport, computer: LinkedComputer): LinkAttempt {
    val secured = try {
      streams.open(transport, computer.phone, ExpectedComputer.WithPin(computer.pin))
    } catch (e: HandshakeException) {
      return failed(transport, e.reason, e)
    }
    val http = LinkHttp(secured, timeouts, timings, ::isPhoneRoute, HttpDebugLog.interceptor(log))
    var opened = false
    try {
      val answer = http.hello(timings.hello)
      if (answer !is ApiResult.Ok) return failed(transport, answer.failure() ?: LinkFailure.MALFORMED)
      // A computer of another version says so here, and the rest of its answer may look different.
      if (answer.value.protocol != LinkParameters.PROTOCOL) return failed(transport, LinkFailure.INCOMPATIBLE)
      val hello = try {
        answer.value.toHello()
      } catch (e: MalformedAnswerException) {
        return failed(transport, LinkFailure.MALFORMED, e)
      }
      if (hello.computerId != computer.id) return failed(transport, LinkFailure.WRONG_COMPUTER)
      opened = true
      return LinkAttempt.Opened(OkHttpLinkSession(transport.kind, hello, http, timings))
    } finally {
      if (!opened) http.close()
    }
  }

  private fun failed(transport: LinkTransport, reason: LinkFailure, error: Throwable? = null): LinkAttempt {
    log.w("link.no_session", error) { "${transport.kind}: $reason" }
    return LinkAttempt.Failed(reason)
  }

  /** The two steps of a pairing are not part of a session: a phone that is already paired has nothing to do there. */
  private fun isPhoneRoute(url: HttpUrl): Boolean =
    url.encodedPath.startsWith(PHONE) && !url.encodedPath.startsWith(PAIR)

  private companion object {
    const val PHONE = "/api/phone/"
    const val PAIR = "/api/phone/pair"
  }
}

/** The session of [LinkConnector]. */
private class OkHttpLinkSession(
  override val transport: TransportKind,
  override val hello: LinkHello,
  override val http: LinkHttp,
  private val timings: LinkTimings,
) : CarriedSession {
  override val state: StateFlow<LinkState> get() = http.state

  override fun retire() = http.retire()

  override suspend fun finish() = http.finish(timings.finishing)

  /**
   * 3.5 asks for a PING at this moment. OkHttp sends its PINGs by the clock and offers no way to send one, so this asks
   * `hello` again: the smallest request there is, and an answer of any kind will do.
   */
  override suspend fun answers(): Boolean = try {
    http.client(timings.check).newCall(LinkHttp.request(LinkParameters.HELLO).build()).await().close()
    true
  } catch (_: IOException) {
    false
  }

  override fun close() = http.close()
}

private suspend fun LinkHttp.hello(limit: Duration): ApiResult<LinkHelloDto> =
  client(limit).newCall(LinkHttp.request(LinkParameters.HELLO).build()).exchange(limit.seconds.toInt()) { body ->
    ComputerJson.decodeFromString(LinkHelloDto.serializer(), body)
  }
