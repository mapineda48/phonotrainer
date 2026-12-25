package com.mapineda48.phonotrainer.core.testing.link

import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.io.Closeable
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketAddress
import java.net.SocketException
import java.security.Principal
import java.security.PrivateKey
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Optional
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import javax.net.ServerSocketFactory
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509ExtendedKeyManager
import javax.net.ssl.X509ExtendedTrustManager
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockResponseBody
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import mockwebserver3.SocketEffect
import okhttp3.Protocol
import okio.BufferedSink

/**
 * The computer's end of the link (docs/phone-link.md 3) for the tests of the phone's: the TLS server, on a connection
 * that the computer itself opened, serving HTTP/2. It recognizes the phones of [knownPhones] and no other, except while
 * it shows a pairing code ([showCode]): then it lets anybody in, for the two routes of the pairing (4.2).
 *
 * It answers `hello` by itself; a test says what the other routes answer with [on]. The knobs of the constructor make
 * it a computer the phone must refuse.
 */
class LinkComputer(
  val identity: SoftwareIdentity = SoftwareIdentity.create("computer"),
  tlsVersion: String = "TLSv1.3",
  /** Whether it speaks `h2`; a computer that does not still says so in TLS, unless [negotiates] is false. */
  speaksHttp2: Boolean = true,
  negotiates: Boolean = true,
  asksWhoThePhoneIs: Boolean = true,
) : Closeable {
  private val dialed = LinkedBlockingQueue<Optional<Socket>>()
  private val kinds = CopyOnWriteArrayList<TransportKind>()
  private val sockets = CopyOnWriteArrayList<Socket>()
  private val routes = ConcurrentHashMap<String, (RecordedRequest) -> MockResponse>()
  private val lines = CopyOnWriteArrayList<EventLines>()

  /** The pins it lets in. */
  val knownPhones: MutableSet<KeyPin> = ConcurrentHashMap.newKeySet()

  /** The pins of the phones that finished the handshake or were refused in it, in order. */
  val phonesSeen = CopyOnWriteArrayList<KeyPin>()

  /** Everything that was asked of it. */
  val requests = CopyOnWriteArrayList<RecordedRequest>()

  var computerId: String = "11111111-1111-4111-8111-111111111111"
  var libraryId: String = "22222222-2222-4222-8222-222222222222"
  var deviceId: String = "33333333-3333-4333-8333-333333333333"
  var name: String = "Study"

  @Volatile private var showsCode = false

  /** What happens to the connection once the next answers are complete. */
  @Volatile
  var afterAnswering: SocketEffect? = null

  private val server = MockWebServer().apply {
    serverSocketFactory = Reversed(dialed)
    useHttps(ServerSockets(tlsContext(tlsVersion).socketFactory, tlsVersion))
    if (asksWhoThePhoneIs) requireClientAuth()
    protocols = if (speaksHttp2) listOf(Protocol.HTTP_2, Protocol.HTTP_1_1) else listOf(Protocol.HTTP_1_1)
    protocolNegotiationEnabled = negotiates
    dispatcher = object : Dispatcher() {
      override fun dispatch(request: RecordedRequest): MockResponse {
        requests += request
        val stranger = pinOf(request)?.let { it !in knownPhones } ?: false
        if (stranger && request.url.encodedPath !in PAIRING) return MockResponse(code = 404)
        return routes[request.url.encodedPath]?.invoke(request) ?: MockResponse(code = 404)
      }

      override fun peek(): MockResponse = MockResponse.Builder().onResponseEnd(afterAnswering).build()
    }
    start(InetAddress.getLoopbackAddress(), 0)
  }

  init {
    on(HELLO) { request -> json(hello(kinds[request.connectionIndex])) }
  }

  /** What [path] answers from now on. */
  fun on(path: String, answer: (RecordedRequest) -> MockResponse) {
    routes[path] = answer
  }

  /**
   * "Connect a phone": it shows a code, new or with [secret], until [hideCode]. A phone that ends well is known from then
   * on. [ComputerPairing.person] may block: every phone is answered on a thread of its own connection.
   */
  fun showCode(secret: ByteArray? = null): ComputerPairing {
    val granted = { ComputerPairing.Grant(deviceId, computerId, libraryId, name) }
    val pairing =
      if (secret == null) ComputerPairing(identity.pin, grant = granted) else ComputerPairing(identity.pin, secret, granted)
    on(PAIR_START) { request ->
      val phone = checkNotNull(pinOf(request)) { "the phone showed no key" }
      pairing.start(request.connectionIndex, phone, request.body?.utf8().orEmpty()).let { json(it.body, it.code) }
    }
    on(PAIR_FINISH) { request ->
      val answer = pairing.finish(request.connectionIndex, request.body?.utf8().orEmpty())
      pairing.paired?.let { knownPhones += it }
      json(answer.body, answer.code)
    }
    showsCode = true
    return pairing
  }

  fun hideCode() {
    showsCode = false
  }

  private fun pinOf(request: RecordedRequest): KeyPin? =
    (request.handshake?.peerCertificates?.firstOrNull() as? X509Certificate)?.let(KeyPin::of)

  /** `GET /api/phone/events` answers with these lines, as they are sent (3.4). */
  fun events(): EventLines {
    val sent = EventLines().also(lines::add)
    on(EVENTS) {
      MockResponse.Builder().addHeader("Content-Type", "application/x-ndjson").body(sent).build()
    }
    return sent
  }

  /** The body of `hello` over [transport] (3.3). */
  fun hello(transport: TransportKind): String =
    """{"protocol": 2, "api_version": 8, "computer_id": "$computerId", "library_id": "$libraryId", """ +
      """"device_id": "$deviceId", "name": "$name", "transport": "${transport.name.lowercase()}", """ +
      """"capabilities": {"renditions": true, "resumable_uploads": true, "max_upload_bytes": 1000000000, """ +
      """"max_chunk_bytes": 4194304, "max_link_duration_s": 3600, "free_bytes": 50000000000}}"""

  fun json(body: String, code: Int = 200): MockResponse =
    MockResponse.Builder().code(code).addHeader("Content-Type", "application/json").body(body).build()

  /** Every connection breaks at once, without a word. */
  fun cut() = sockets.forEach { it.close() }

  /** Opens a connection to the phone, which listens on [port] of the loopback. */
  internal fun dial(port: Int, kind: TransportKind) {
    val socket = Socket(InetAddress.getLoopbackAddress(), port)
    sockets += socket
    kinds += kind
    dialed.put(Optional.of(socket))
  }

  override fun close() {
    lines.forEach { it.end() }
    cut()
    server.close()
  }

  private fun tlsContext(version: String): SSLContext =
    SSLContext.getInstance(version).apply { init(arrayOf(OwnKey(identity)), arrayOf(KnownPhones()), null) }

  private inner class KnownPhones : X509ExtendedTrustManager() {
    private fun check(chain: Array<out X509Certificate>) {
      val pin = KeyPin.of(chain.first()) ?: throw CertificateException("Not a key of the link.")
      phonesSeen += pin
      if (pin !in knownPhones && !showsCode) throw CertificateException("Not a paired phone.")
    }

    override fun checkClientTrusted(chain: Array<out X509Certificate>, authType: String?) = check(chain)

    override fun checkClientTrusted(chain: Array<out X509Certificate>, authType: String?, socket: Socket?) =
      check(chain)

    override fun checkClientTrusted(chain: Array<out X509Certificate>, authType: String?, engine: SSLEngine?) =
      check(chain)

    override fun checkServerTrusted(chain: Array<out X509Certificate>, authType: String?) = notAClient()

    override fun checkServerTrusted(chain: Array<out X509Certificate>, authType: String?, socket: Socket?) =
      notAClient()

    override fun checkServerTrusted(chain: Array<out X509Certificate>, authType: String?, engine: SSLEngine?) =
      notAClient()

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()

    private fun notAClient(): Nothing = throw CertificateException("The computer is never the TLS client.")
  }

  companion object {
    const val HELLO: String = "/api/phone/hello"
    const val EVENTS: String = "/api/phone/events"
    const val PAIR_START: String = "/api/phone/pair/start"
    const val PAIR_FINISH: String = "/api/phone/pair/finish"
    private val PAIRING = setOf(PAIR_START, PAIR_FINISH)
  }
}

/** The lines of one event stream, which the test sends when it wants to. */
class EventLines : MockResponseBody {
  private val pending = LinkedBlockingQueue<Optional<String>>()
  private val listening = AtomicInteger()

  /** The requests for these lines that are open, as the computer sees it. */
  val listeners: Int get() = listening.get()

  override val contentLength: Long get() = -1

  /** Sends [text] as it is; a message ends with a line feed. */
  fun sendRaw(text: String) = pending.put(Optional.of(text))

  fun send(message: String) = sendRaw(message + "\n")

  /** Ends the answer properly, as a computer does that closes the channel; so does any later request for it. */
  fun end() = pending.put(Optional.empty())

  override fun writeTo(sink: BufferedSink) {
    listening.incrementAndGet()
    try {
      while (true) {
        val next = pending.poll(NOTICE_MS, TimeUnit.MILLISECONDS)
        if (next != null) sink.writeUtf8(next.orElse(null) ?: return end())
        // With nothing to send too: it fails once the phone has ended its request.
        sink.flush()
      }
    } finally {
      listening.decrementAndGet()
    }
  }

  private companion object {
    const val NOTICE_MS = 20L
  }
}

/** Gives the server the connections that the computer dialed, as if they had been accepted. */
private class Reversed(private val dialed: LinkedBlockingQueue<Optional<Socket>>) : ServerSocketFactory() {
  override fun createServerSocket(): ServerSocket = object : ServerSocket() {
    override fun bind(endpoint: SocketAddress?, backlog: Int) = Unit

    override fun getLocalPort(): Int = 1

    override fun getLocalSocketAddress(): SocketAddress = InetSocketAddress(InetAddress.getLoopbackAddress(), 1)

    override fun accept(): Socket = dialed.take().orElseThrow { SocketException("The computer stopped dialing.") }

    override fun close() {
      dialed.put(Optional.empty())
      super.close()
    }
  }

  override fun createServerSocket(port: Int): ServerSocket = createServerSocket()

  override fun createServerSocket(port: Int, backlog: Int): ServerSocket = createServerSocket()

  override fun createServerSocket(port: Int, backlog: Int, ifAddress: InetAddress?): ServerSocket = createServerSocket()
}

/** Server sockets that speak [version] of TLS and no other. */
private class ServerSockets(private val real: SSLSocketFactory, private val version: String) : SSLSocketFactory() {
  override fun createSocket(s: Socket?, host: String?, port: Int, autoClose: Boolean): Socket =
    (real.createSocket(s, host, port, autoClose) as SSLSocket).apply { enabledProtocols = arrayOf(version) }

  override fun getDefaultCipherSuites(): Array<String> = real.defaultCipherSuites

  override fun getSupportedCipherSuites(): Array<String> = real.supportedCipherSuites

  override fun createSocket(host: String?, port: Int): Socket = unused()

  override fun createSocket(host: String?, port: Int, localHost: InetAddress?, localPort: Int): Socket = unused()

  override fun createSocket(host: InetAddress?, port: Int): Socket = unused()

  override fun createSocket(address: InetAddress?, port: Int, localAddress: InetAddress?, localPort: Int): Socket =
    unused()

  private fun unused(): Nothing = throw UnsupportedOperationException("The server only wraps connections it has.")
}

private class OwnKey(private val identity: SoftwareIdentity) : X509ExtendedKeyManager() {
  private fun aliasFor(keyType: String?): String? = identity.alias.takeIf { keyType.orEmpty().startsWith("EC") }

  override fun chooseServerAlias(keyType: String?, issuers: Array<out Principal>?, socket: Socket?): String? =
    aliasFor(keyType)

  override fun chooseEngineServerAlias(keyType: String?, issuers: Array<out Principal>?, engine: SSLEngine?): String? =
    aliasFor(keyType)

  override fun getServerAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? =
    aliasFor(keyType)?.let { arrayOf(it) }

  override fun getCertificateChain(alias: String?): Array<X509Certificate> = arrayOf(identity.certificate)

  override fun getPrivateKey(alias: String?): PrivateKey = identity.privateKey

  override fun getClientAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? = null

  override fun chooseClientAlias(
    keyTypes: Array<out String>?,
    issuers: Array<out Principal>?,
    socket: Socket?,
  ): String? = null
}
