package com.mapineda48.phonotrainer.core.network.link

import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkOffer
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import com.mapineda48.phonotrainer.core.network.api.PairingOpening
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.http.NetworkTimeouts
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import java.io.File
import java.security.KeyFactory
import java.security.KeyStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The phone's key in the real Android Keystore (docs/phone-link.md 3.7), used by the platform's own TLS: what no test
 * on the JVM can show. The computer is on the other side of the loopback, and dials.
 */
@RunWith(AndroidJUnit4::class)
internal class KeystoreIdentityTest {
  private val identities = KeystorePhoneIdentities(Dispatchers.IO)
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
  private val timings = LinkTimings()
  private val streams = SecureStreams(LinkTls(), timings, Dispatchers.IO)
  private val connector = LinkConnector(streams, NetworkTimeouts(), timings, PhonoLog.NONE)
  private val sessions = DefaultLinkSessions(connector, timings, scope, Dispatchers.IO, PhonoLog.NONE)
  private val computer = LinkComputer()
  private lateinit var phone: PhoneIdentity

  @Before
  fun makeTheKey() = runBlocking<Unit> { phone = identities.create() }

  @After
  fun close() = runBlocking {
    sessions.close()
    scope.cancel()
    computer.close()
    identities.delete(phone.alias)
  }

  @Test
  fun aKeyOfTheKeystoreSignsTheHandshake() = runBlocking<Unit> {
    computer.knownPhones += phone.pin

    val offer = sessions.connect(DialedTransport(computer, TransportKind.USB), paired())

    assertThat(offer).isInstanceOf(LinkOffer.Current::class.java)
    assertThat((offer as LinkOffer.Current).session.hello.name).isEqualTo("Study")
    val hello = computer.requests.single()
    assertThat(hello.handshake?.tlsVersion?.javaName).isEqualTo("TLSv1.3")
    assertThat(hello.version).isEqualTo("HTTP/2")
    assertThat(computer.phonesSeen).containsExactly(phone.pin)
  }

  @Test
  fun aPhoneTheComputerDoesNotKnowIsHungUpOn() = runBlocking<Unit> {
    val offer = sessions.connect(DialedTransport(computer), paired())

    assertThat(offer).isEqualTo(LinkOffer.Failed(LinkFailure.HUNG_UP))
  }

  @Test
  fun aPairingShowsTheSameKey() = runBlocking<Unit> {
    computer.knownPhones += phone.pin
    val pairing = DefaultPairingLinks(streams, NetworkTimeouts(), timings, PhonoLog.NONE)

    val opening = pairing.open(DialedTransport(computer), phone, ExpectedComputer.AnyKey) as PairingOpening.Opened

    opening.link.use { link ->
      assertThat(link.phonePin).isEqualTo(phone.pin)
      assertThat(link.computerPin).isEqualTo(computer.identity.pin)
    }
  }

  @Test
  fun theKeyOnlySignsAndCannotBeRead() {
    val key = phone.privateKey
    val info = KeyFactory.getInstance(key.algorithm, KeystorePhoneIdentities.PROVIDER)
      .getKeySpec(key, KeyInfo::class.java) as KeyInfo

    assertThat(key.encoded).isNull()
    assertThat(info.purposes).isEqualTo(KeyProperties.PURPOSE_SIGN)
    assertThat(info.digests.asList()).containsExactly(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_NONE)
    assertThat(info.keySize).isEqualTo(256)
    assertThat(info.isUserAuthenticationRequired).isFalse()
  }

  /**
   * What the computer's reader of certificates has to cope with. The certificate is left with the test's results, where
   * `crates/link/tests/android-certificate.der` comes from; the key that signed it is deleted with this test.
   */
  @Test
  fun theCertificateIsWhatTheComputerExpects() {
    val certificate = phone.certificate

    assertThat(certificate.version).isEqualTo(3)
    assertThat(certificate.subjectX500Principal.name).isEqualTo("CN=device")
    assertThat(certificate.issuerX500Principal).isEqualTo(certificate.subjectX500Principal)
    assertThat(certificate.sigAlgName.uppercase()).isEqualTo("SHA256WITHECDSA")
    assertThat(KeyPin.of(certificate)).isEqualTo(phone.pin)
    certificate.verify(certificate.publicKey)

    InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")?.let { folder ->
      File(folder, "android-certificate.der").writeBytes(certificate.encoded)
    }
  }

  @Test
  fun aKeyIsFoundByItsNameUntilItIsDeleted() = runBlocking<Unit> {
    val other = identities.create()

    assertThat(other.alias).isNotEqualTo(phone.alias)
    assertThat(other.pin).isNotEqualTo(phone.pin)
    assertThat(identities.find(phone.alias)?.pin).isEqualTo(phone.pin)

    identities.delete(other.alias)
    identities.delete(other.alias)

    assertThat(identities.find(other.alias)).isNull()
    assertThat(identities.find(phone.alias)?.pin).isEqualTo(phone.pin)
  }

  /** What a pairing leaves when the system ends the app in the middle of it. */
  @Test
  fun theKeysNobodyUsesAreDeletedAndNoOther() = runBlocking<Unit> {
    val left = List(2) { identities.create() }
    val store = KeyStore.getInstance(KeystorePhoneIdentities.PROVIDER).apply { load(null) }
    val others = store.aliases().toList().filterNot { it.startsWith(KeystorePhoneIdentities.PREFIX) }

    identities.deleteAllBut(phone.alias)

    assertThat(left.map { identities.find(it.alias) }).containsExactly(null, null)
    assertThat(identities.find(phone.alias)?.pin).isEqualTo(phone.pin)
    assertThat(store.aliases().toList()).containsAtLeastElementsIn(others)
  }

  @Test
  fun noOtherEntryOfTheKeystoreIsTouched() = runBlocking<Unit> {
    val store = KeyStore.getInstance(KeystorePhoneIdentities.PROVIDER).apply { load(null) }

    assertThat(phone.alias).startsWith(KeystorePhoneIdentities.PREFIX)
    assertThat(store.containsAlias(phone.alias)).isTrue()
    assertThat(identities.find("somebody_elses_key")).isNull()
  }

  private fun paired() = LinkedComputer(ServerId(computer.computerId), computer.identity.pin, phone)
}
