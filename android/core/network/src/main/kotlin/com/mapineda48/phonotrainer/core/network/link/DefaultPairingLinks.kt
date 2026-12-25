package com.mapineda48.phonotrainer.core.network.link

import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.PairingChallenge
import com.mapineda48.phonotrainer.core.network.api.PairingLink
import com.mapineda48.phonotrainer.core.network.api.PairingLinks
import com.mapineda48.phonotrainer.core.network.api.PairingOpening
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.client.OneShotJsonBody
import com.mapineda48.phonotrainer.core.network.dto.ComputerJson
import com.mapineda48.phonotrainer.core.network.dto.LinkGrantDto
import com.mapineda48.phonotrainer.core.network.dto.PairChallengeDto
import com.mapineda48.phonotrainer.core.network.dto.PairFinishDto
import com.mapineda48.phonotrainer.core.network.dto.PairStartDto
import com.mapineda48.phonotrainer.core.network.dto.textOf
import com.mapineda48.phonotrainer.core.network.dto.toChallenge
import com.mapineda48.phonotrainer.core.network.dto.toGrant
import com.mapineda48.phonotrainer.core.network.http.HttpDebugLog
import com.mapineda48.phonotrainer.core.network.http.LinkHttp
import com.mapineda48.phonotrainer.core.network.http.NetworkTimeouts
import com.mapineda48.phonotrainer.core.network.http.exchange
import com.mapineda48.phonotrainer.core.network.service.ApiFactory
import java.time.Duration
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.serialization.KSerializer
import okhttp3.MediaType.Companion.toMediaType

/** Opens the connections of [PairingLinks]. */
@Singleton
internal class DefaultPairingLinks @Inject constructor(
  private val streams: SecureStreams,
  private val timeouts: NetworkTimeouts,
  private val timings: LinkTimings,
  private val log: PhonoLog,
) : PairingLinks {
  override suspend fun open(
    transport: LinkTransport,
    phone: PhoneIdentity,
    expected: ExpectedComputer,
  ): PairingOpening {
    require(transport.kind != TransportKind.REMOTE) { "Whoever pairs has to be there." }
    return try {
      PairingOpening.Opened(PairingConnection(streams.open(transport, phone, expected), timeouts, timings, log))
    } catch (e: HandshakeException) {
      log.w("link.no_pairing", e) { "${transport.kind}: ${e.reason}" }
      PairingOpening.Failed(e.reason)
    }
  }
}

/**
 * The connection of one pairing (docs/phone-link.md 4.2). It keeps its HTTP client to itself, and that client knows the
 * two routes and no other, because the key at the other end may be anybody's.
 */
private class PairingConnection(
  secured: SecuredStream,
  timeouts: NetworkTimeouts,
  private val timings: LinkTimings,
  log: PhonoLog,
) : PairingLink {
  private val http = LinkHttp(secured, timeouts, timings, { it.encodedPath in ROUTES }, HttpDebugLog.interceptor(log))

  override val computerPin: KeyPin = secured.computerPin
  override val phonePin: KeyPin = secured.phonePin

  override suspend fun start(seal: ByteArray): ApiResult<PairingChallenge> = post(
    LinkParameters.PAIR_START, PairStartDto.serializer(), PairStartDto(LinkParameters.PROTOCOL, textOf(seal)),
    timings.hello,
  ) { body -> ComputerJson.decodeFromString(PairChallengeDto.serializer(), body).toChallenge() }

  override suspend fun finish(nonce: ByteArray, proof: ByteArray, name: String): ApiResult<LinkGrant> = post(
    LinkParameters.PAIR_FINISH, PairFinishDto.serializer(), PairFinishDto(textOf(nonce), textOf(proof), name),
    timings.confirmation,
  ) { body -> ComputerJson.decodeFromString(LinkGrantDto.serializer(), body).toGrant() }

  override fun close() = http.close()

  private suspend fun <B, T> post(
    path: String,
    serializer: KSerializer<B>,
    body: B,
    limit: Duration,
    map: (String) -> T,
  ): ApiResult<T> {
    val json = ComputerJson.encodeToString(serializer, body).toByteArray(Charsets.UTF_8)
    val request = LinkHttp.request(path).post(OneShotJsonBody(json, JSON)).build()
    return http.client(limit).newCall(request).exchange(limit.seconds.toInt(), map)
  }

  private companion object {
    val ROUTES = setOf(LinkParameters.PAIR_START, LinkParameters.PAIR_FINISH)
    val JSON = ApiFactory.JSON.toMediaType()
  }
}
