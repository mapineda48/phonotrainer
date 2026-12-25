package com.mapineda48.phonotrainer.core.network.link

import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.ProbeOutcome
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import java.io.IOException
import javax.inject.Inject
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withTimeoutOrNull

/** What sessions and pairings begin with: the transport's stream, and TLS on it (docs/phone-link.md 3.3). */
internal class SecureStreams @Inject constructor(
  private val tls: LinkTls,
  private val timings: LinkTimings,
  @IoDispatcher private val io: CoroutineDispatcher,
) {
  /** @throws HandshakeException with the reason why there is none; the stream is closed by then. */
  suspend fun open(transport: LinkTransport, phone: PhoneIdentity, expected: ExpectedComputer): SecuredStream {
    val stream = try {
      transport.stream()
    } catch (e: IOException) {
      throw HandshakeException(LinkFailure.NO_STREAM, e)
    }
    val raw = StreamSocket(stream, timings.stuckWrite)
    var secured: SecuredStream? = null
    try {
      withTimeoutOrNull(timings.handshake.toMillis()) {
        secured = closingOnCancel(raw) { tls.handshake(raw, phone, expected) }
      }
      return secured ?: throw HandshakeException(LinkFailure.TIMED_OUT)
    } finally {
      if (secured == null) raw.close()
    }
  }

  /** Runs [block], which waits on [raw] without knowing of coroutines: closing the stream is what interrupts it. */
  private suspend fun <T> closingOnCancel(raw: StreamSocket, block: () -> T): T = coroutineScope {
    // As a result, because a failure caused by that closing would otherwise take the place of the cancellation.
    val work = async(io) { runCatching(block) }
    try {
      work.await().getOrThrow()
    } catch (e: CancellationException) {
      raw.close()
      throw e
    }
  }
}

/** Why a first exchange that did not succeed leaves the phone without a session. */
internal fun ApiResult<*>.failure(): LinkFailure? = when (this) {
  is ApiResult.Ok -> null
  is ApiResult.Refused -> if (code == DEVICE_REVOKED) LinkFailure.REVOKED else LinkFailure.REFUSED
  is ApiResult.Failed -> {
    val error = error
    when {
      error == AppError.Computer.Malformed -> LinkFailure.MALFORMED
      error is AppError.Computer.Unreachable && error.reason is ProbeOutcome.NoAnswer -> LinkFailure.TIMED_OUT
      // A computer that does not know this phone says so in TLS, after the phone's side of the handshake is done, and
      // the phone only sees the connection end (3.1).
      else -> LinkFailure.HUNG_UP
    }
  }
}

private const val DEVICE_REVOKED = "device_revoked"
