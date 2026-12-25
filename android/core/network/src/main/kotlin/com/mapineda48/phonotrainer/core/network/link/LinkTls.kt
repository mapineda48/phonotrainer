package com.mapineda48.phonotrainer.core.network.link

import android.annotation.SuppressLint
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import java.io.EOFException
import java.io.IOException
import java.net.Socket
import java.security.Principal
import java.security.PrivateKey
import java.security.Provider
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SNIHostName
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.SSLException
import javax.net.ssl.SSLSession
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509ExtendedKeyManager
import javax.net.ssl.X509ExtendedTrustManager

/** The two sides did not get as far as a session; [reason] is what the phone can say about it. */
internal class HandshakeException(val reason: LinkFailure, cause: Throwable? = null) :
  IOException("No session with the computer: $reason.", cause)

/** A stream on which both sides have shown their keys. The pins are of the certificates of this very connection. */
internal class SecuredStream(
  val raw: StreamSocket,
  val tls: SSLSocket,
  val trust: ComputerTrust,
  val computerPin: KeyPin,
  val phonePin: KeyPin,
)

/**
 * TLS as docs/phone-link.md 3.2 fixes it, on the phone's side: version 1.3 alone, `h2` alone, the constant server name,
 * the phone's certificate, and the computer's key compared by its pin and by nothing else.
 *
 * The handshake is made here and not by OkHttp, which would always offer `http/1.1` as well, and whose failures do not
 * say whether the key was wrong or the stream was cut. OkHttp then gets a socket whose handshake is already done.
 *
 * Each handshake has a context of its own, so there is never an earlier session to resume, whatever the platform does
 * with the tickets a computer might send. [provider] is the platform's own unless a test names another.
 */
internal class LinkTls(private val provider: Provider? = null) {
  /** Blocks until the handshake ends or [raw] is closed. @throws HandshakeException */
  fun handshake(raw: StreamSocket, phone: PhoneIdentity, expected: ExpectedComputer): SecuredStream {
    val trust = ComputerTrust(expected)
    val context = provider?.let { SSLContext.getInstance(LinkParameters.TLS, it) }
      ?: SSLContext.getInstance(LinkParameters.TLS)
    context.init(arrayOf(PhoneKeyManager(phone)), arrayOf(trust), null)
    val tls = try {
      connected(context, raw).also(SSLSocket::startHandshake)
    } catch (e: IOException) {
      val reason = when {
        trust.refused -> LinkFailure.WRONG_KEY
        e is SSLException && !e.isEndOfStream() -> LinkFailure.INCOMPATIBLE
        else -> LinkFailure.HUNG_UP
      }
      throw HandshakeException(reason, e)
    }
    return recognized(raw, tls, trust, phone)
  }

  private fun connected(context: SSLContext, raw: StreamSocket): SSLSocket {
    val tls = context.socketFactory
      .createSocket(raw, LinkParameters.SERVER_NAME, LinkParameters.PORT, true) as SSLSocket
    tls.useClientMode = true
    tls.sslParameters = tls.sslParameters.apply {
      protocols = arrayOf(LinkParameters.TLS)
      applicationProtocols = arrayOf(LinkParameters.ALPN)
      serverNames = listOf(SNIHostName(LinkParameters.SERVER_NAME))
    }
    return tls
  }

  private fun recognized(raw: StreamSocket, tls: SSLSocket, trust: ComputerTrust, phone: PhoneIdentity): SecuredStream {
    val session = tls.session
    val computerPin = trust.pinOf(session)
    val phonePin = (session.localCertificates?.firstOrNull() as? X509Certificate)?.let(KeyPin::of)
    val agreed = session.protocol == LinkParameters.TLS && tls.applicationProtocol == LinkParameters.ALPN &&
      computerPin != null && phonePin == phone.pin
    if (!agreed) throw HandshakeException(LinkFailure.INCOMPATIBLE)
    return SecuredStream(raw, tls, trust, checkNotNull(computerPin), checkNotNull(phonePin))
  }

  /** Both libraries report the end of the stream during a handshake as a failure of TLS, with this as its cause. */
  private fun Throwable.isEndOfStream(): Boolean = generateSequence(this) { it.cause }.any { it is EOFException }
}

/**
 * Recognizes the computer by its pin. No certificate authority is ever asked, and names and dates are not looked at
 * (docs/phone-link.md 3.2): the pairing vouches for the key, and the library still checks that the other side holds it.
 *
 * [ExpectedComputer.AnyKey] accepts a key nobody has seen before: it is for the two requests of a pairing with a typed
 * code, and only [DefaultPairingLinks] passes it on.
 *
 * Lint is silenced because it warns of any trust manager written by hand, as most of them accept everything.
 */
@SuppressLint("CustomX509TrustManager")
internal class ComputerTrust(private val expected: ExpectedComputer) : X509ExtendedTrustManager() {
  /** The other side showed a key that is not the expected one. */
  @Volatile
  var refused = false
    private set

  /** The pin of the key of [session]'s other side, or null when it is not the one expected. */
  fun pinOf(session: SSLSession): KeyPin? = accepted(session.peerCertificates?.firstOrNull() as? X509Certificate)

  private fun accepted(certificate: X509Certificate?): KeyPin? {
    val pin = certificate?.let(KeyPin::of) ?: return null
    return when (expected) {
      is ExpectedComputer.WithPin -> pin.takeIf { it == expected.pin }
      ExpectedComputer.AnyKey -> pin
    }
  }

  private fun check(chain: Array<out X509Certificate>?) {
    if (accepted(chain?.firstOrNull()) != null) return
    refused = true
    throw CertificateException("This is not the key of the paired computer.")
  }

  override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) = check(chain)

  override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?, socket: Socket?) =
    check(chain)

  override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?, engine: SSLEngine?) =
    check(chain)

  override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) = neverAServer()

  override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?, socket: Socket?) =
    neverAServer()

  override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?, engine: SSLEngine?) =
    neverAServer()

  override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()

  private fun neverAServer(): Nothing = throw CertificateException("The phone is never the TLS server.")
}

/** Shows [phone]'s certificate whatever issuers the computer names: the certificates are self-signed. */
private class PhoneKeyManager(private val phone: PhoneIdentity) : X509ExtendedKeyManager() {
  private fun aliasFor(keyTypes: Array<out String>?): String? =
    phone.alias.takeIf { keyTypes.orEmpty().any { type -> type.startsWith(KEY_TYPE) } }

  override fun chooseClientAlias(
    keyTypes: Array<out String>?,
    issuers: Array<out Principal>?,
    socket: Socket?,
  ): String? = aliasFor(keyTypes)

  override fun chooseEngineClientAlias(
    keyTypes: Array<out String>?,
    issuers: Array<out Principal>?,
    engine: SSLEngine?,
  ): String? = aliasFor(keyTypes)

  override fun getClientAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? =
    keyType?.let { type -> aliasFor(arrayOf(type)) }?.let { arrayOf(it) }

  override fun getCertificateChain(alias: String?): Array<X509Certificate> = arrayOf(phone.certificate)

  override fun getPrivateKey(alias: String?): PrivateKey = phone.privateKey

  override fun getServerAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? = null

  override fun chooseServerAlias(keyType: String?, issuers: Array<out Principal>?, socket: Socket?): String? = null

  private companion object {
    const val KEY_TYPE = "EC"
  }
}
