package com.mapineda48.phonotrainer.core.network.http

import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.link.LinkParameters
import com.mapineda48.phonotrainer.core.network.link.LinkTimings
import com.mapineda48.phonotrainer.core.network.link.NOWHERE
import com.mapineda48.phonotrainer.core.network.link.SecuredStream
import java.io.IOException
import java.net.InetAddress
import java.net.Proxy
import java.net.Socket
import java.time.Duration
import java.util.EnumMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.SocketFactory
import javax.net.ssl.SSLSocketFactory
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.Call
import okhttp3.ConnectionPool
import okhttp3.ConnectionSpec
import okhttp3.Dispatcher
import okhttp3.EventListener
import okhttp3.HttpUrl
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.TlsVersion

/** The session takes no more requests: another one took its place, or its stream ended. */
internal class SessionOverException : IOException("The session with the computer is over.")

/**
 * The HTTP client of one session (docs/phone-link.md 3.2, 3.3): HTTP/2 over [secured], and never over anything else.
 *
 * OkHttp opens connections as it sees fit, so everything it could open one with is cut here: the name is answered with
 * an address nothing connects to, no other host or path than those [serves] allows gets past the first interceptor,
 * and the socket factory has the one stream to give. If OkHttp asks for a second, it will put no more requests on the
 * first (the computer said GOAWAY, or reset one of its answers), so the session starts to retire.
 *
 * The first request must go alone: until its connection is in the pool, a second one would ask for a stream of its
 * own. That is why nobody gets a session before its `hello` was answered.
 */
internal class LinkHttp(
  private val secured: SecuredStream,
  private val timeouts: NetworkTimeouts,
  private val timings: LinkTimings,
  private val serves: (HttpUrl) -> Boolean,
  debugLog: Interceptor? = null,
) {
  private val currentState = MutableStateFlow(LinkState.OPEN)
  private val running = MutableStateFlow(0)
  private val pool = ConnectionPool(1, POOL_DAYS, TimeUnit.DAYS)
  private val clients = EnumMap<Profile, OkHttpClient>(Profile::class.java)
  private val calls = Dispatcher().apply {
    maxRequests = MAX_CALLS
    maxRequestsPerHost = MAX_CALLS
  }
  private val base: OkHttpClient = OkHttpClient.Builder()
    .dns { name -> if (name == LinkParameters.SERVER_NAME) listOf(NOWHERE) else throw NoDnsException(name) }
    .proxy(Proxy.NO_PROXY)
    .socketFactory(OneStream(secured.raw, ::retire))
    .sslSocketFactory(SecuredAlready(secured), secured.trust)
    .hostnameVerifier { _, session -> secured.trust.pinOf(session) == secured.computerPin }
    .connectionSpecs(listOf(TLS_1_3))
    // OkHttp insists on naming HTTP/1.1 too. It is never offered: the handshake is over by now, and it chose `h2`.
    .protocols(listOf(Protocol.HTTP_2, Protocol.HTTP_1_1))
    .pingInterval(timings.ping)
    .connectionPool(pool)
    .dispatcher(calls)
    .followRedirects(false)
    .followSslRedirects(false)
    .retryOnConnectionFailure(false)
    .fastFallback(false)
    .eventListener(CallCount(running))
    .addInterceptor(::guard)
    .addInterceptor(::capped)
    .apply { debugLog?.let(::addNetworkInterceptor) }
    .build()

  val state: StateFlow<LinkState> = currentState.asStateFlow()

  init {
    secured.raw.ended.invokeOnCompletion { currentState.value = LinkState.CLOSED }
  }

  /** The client for requests of [profile]: they all share the one connection. */
  fun client(profile: Profile): OkHttpClient = synchronized(clients) {
    clients.getOrPut(profile) {
      val builder = timeouts.applyTo(base.newBuilder(), profile)
      if (profile == Profile.CHANNEL) builder.readTimeout(timings.eventSilence).callTimeout(Duration.ZERO)
      builder.build()
    }
  }

  /** A client for one kind of request that ends within [limit], answer included. */
  fun client(limit: Duration): OkHttpClient =
    base.newBuilder().readTimeout(limit).writeTimeout(limit).callTimeout(limit).build()

  /** From now on new requests are refused; those that are running go on. */
  fun retire() = currentState.update { if (it == LinkState.OPEN) LinkState.RETIRING else it }

  /** Waits until nothing is running, at most [limit], and closes. */
  suspend fun finish(limit: Duration) {
    val idle = withTimeoutOrNull(limit.toMillis()) { running.first { it == 0 } }
    // With nothing running, closing the connection says goodbye; otherwise it would wait for what is stuck in it.
    if (idle != null) pool.evictAll()
    close()
  }

  /** Ends the stream, and with it whatever is running. */
  fun close() {
    secured.raw.close()
    calls.cancelAll()
    pool.evictAll()
  }

  private fun guard(chain: Interceptor.Chain): Response {
    val url = chain.request().url
    val here = url.isHttps && url.host == LinkParameters.SERVER_NAME && url.port == LinkParameters.PORT
    if (!here || !serves(url)) throw GuardedException("The session does not serve this address.")
    if (currentState.value != LinkState.OPEN) throw SessionOverException()
    return chain.proceed(chain.request())
  }

  /** Every answer has its cap but the events, which never end: their reader bounds each line. */
  private fun capped(chain: Interceptor.Chain): Response =
    if (chain.request().url.encodedPath == LinkParameters.EVENTS) {
      chain.proceed(chain.request())
    } else {
      BodyCapInterceptor.intercept(chain)
    }

  companion object {
    private val TLS_1_3 = ConnectionSpec.Builder(ConnectionSpec.MODERN_TLS)
      .allEnabledCipherSuites()
      .tlsVersions(TlsVersion.TLS_1_3)
      .build()

    /**
     * The requests at once, the events included. OkHttp allows five per host, which the events and four downloads
     * would use up; and past the number the computer allows, OkHttp would want a second connection.
     */
    const val MAX_CALLS = 16

    // The PINGs decide when an idle session ends, not the pool.
    private const val POOL_DAYS = 365L

    /** The address of [path] in any session. */
    fun url(path: String): HttpUrl = checkNotNull(BASE.resolve(path)) { "not a path: $path" }

    fun request(path: String): Request.Builder = Request.Builder().url(url(path))

    val BASE: HttpUrl = HttpUrl.Builder().scheme("https").host(LinkParameters.SERVER_NAME).build()
  }
}

/** Hands out [stream] once. Being asked again, it tells [askedAgain] and refuses. */
private class OneStream(private val stream: Socket, private val askedAgain: () -> Unit) : SocketFactory() {
  private val given = AtomicBoolean()

  override fun createSocket(): Socket {
    if (given.compareAndSet(false, true)) return stream
    askedAgain()
    throw SessionOverException()
  }

  override fun createSocket(host: String?, port: Int): Socket = throw NoDnsException(host.orEmpty())

  override fun createSocket(host: String?, port: Int, localHost: InetAddress?, localPort: Int): Socket =
    throw NoDnsException(host.orEmpty())

  override fun createSocket(host: InetAddress?, port: Int): Socket = throw SessionOverException()

  override fun createSocket(address: InetAddress?, port: Int, localAddress: InetAddress?, localPort: Int): Socket =
    throw SessionOverException()
}

/** Gives OkHttp the TLS socket that [secured] already has over the stream; starting its handshake again is harmless. */
private class SecuredAlready(private val secured: SecuredStream) : SSLSocketFactory() {
  override fun createSocket(s: Socket?, host: String?, port: Int, autoClose: Boolean): Socket =
    if (s === secured.raw) secured.tls else throw SessionOverException()

  override fun getDefaultCipherSuites(): Array<String> = secured.tls.enabledCipherSuites

  override fun getSupportedCipherSuites(): Array<String> = secured.tls.supportedCipherSuites

  override fun createSocket(host: String?, port: Int): Socket = throw SessionOverException()

  override fun createSocket(host: String?, port: Int, localHost: InetAddress?, localPort: Int): Socket =
    throw SessionOverException()

  override fun createSocket(host: InetAddress?, port: Int): Socket = throw SessionOverException()

  override fun createSocket(address: InetAddress?, port: Int, localAddress: InetAddress?, localPort: Int): Socket =
    throw SessionOverException()
}

/** Counts the calls that are running, each until the last byte of its answer was read. */
private class CallCount(private val running: MutableStateFlow<Int>) : EventListener() {
  override fun callStart(call: Call) = running.update { it + 1 }

  override fun callEnd(call: Call) = running.update { it - 1 }

  override fun callFailed(call: Call, ioe: IOException) = running.update { it - 1 }
}
