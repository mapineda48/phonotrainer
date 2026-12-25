package com.mapineda48.phonotrainer.core.network.link

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.common.hash.Sha256
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentities
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentityException
import java.security.GeneralSecurityException
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.ProviderException
import java.security.SecureRandom
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import javax.inject.Inject
import javax.inject.Singleton
import javax.security.auth.x500.X500Principal
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext

/**
 * The phone's keys in the Android Keystore (docs/phone-link.md 3.7): EC P-256, for signing only, never readable, not
 * even by this app. The keystore makes the self-signed certificate that goes with each one.
 *
 * - The digests are `SHA-256` and `NONE`. `NONE` is required: the platform's TLS hashes by itself and then asks the key
 *   for `NONEwithECDSA`.
 * - No lock screen and no fingerprint is asked for: the phone synchronizes while it is locked. A stolen phone is
 *   removed on the computer (3.6).
 * - StrongBox is not used: Android's guide calls it slower, and not needed by most applications.
 * - The names are random, because the key is made before the phone knows which computer it is for (4.2).
 */
@Singleton
internal class KeystorePhoneIdentities @Inject constructor(
  @IoDispatcher private val io: CoroutineDispatcher,
) : PhoneIdentities {
  override suspend fun create(): PhoneIdentity = withContext(io) {
    val alias = PREFIX + Sha256.toHex(ByteArray(NAME_BYTES).also(SecureRandom()::nextBytes))
    try {
      val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVIDER)
      generator.initialize(
        KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
          .setAlgorithmParameterSpec(ECGenParameterSpec(CURVE))
          .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_NONE)
          .setCertificateSubject(X500Principal(SUBJECT))
          .setUserAuthenticationRequired(false)
          .build(),
      )
      generator.generateKeyPair()
      read(alias) ?: throw PhoneIdentityException(IllegalStateException("The new key is not in the keystore."))
    } catch (e: GeneralSecurityException) {
      throw PhoneIdentityException(e)
    } catch (e: ProviderException) {
      throw PhoneIdentityException(e)
    }
  }

  override suspend fun find(alias: String): PhoneIdentity? = withContext(io) {
    try {
      read(alias)
    } catch (_: GeneralSecurityException) {
      // The entry is there and the system will not give the key: the same as not having it.
      null
    }
  }

  override suspend fun delete(alias: String) = withContext(io) {
    if (alias.startsWith(PREFIX)) keyStore().deleteEntry(alias)
  }

  override suspend fun deleteAllBut(alias: String?) = withContext(io) {
    val store = keyStore()
    store.aliases().toList().filter { it.startsWith(PREFIX) && it != alias }.forEach(store::deleteEntry)
  }

  private fun read(alias: String): PhoneIdentity? {
    if (!alias.startsWith(PREFIX)) return null
    val store = keyStore()
    val key = store.getKey(alias, null) as? PrivateKey ?: return null
    val certificate = store.getCertificate(alias) as? X509Certificate ?: return null
    val pin = KeyPin.of(certificate) ?: return null
    return KeystoreIdentity(alias, certificate, key, pin)
  }

  private fun keyStore(): KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

  private class KeystoreIdentity(
    override val alias: String,
    override val certificate: X509Certificate,
    override val privateKey: PrivateKey,
    override val pin: KeyPin,
  ) : PhoneIdentity

  companion object {
    const val PROVIDER = "AndroidKeyStore"

    /** What the names of these keys begin with; no other entry of the keystore is ever read or deleted here. */
    const val PREFIX = "phone_link_"
    private const val NAME_BYTES = 8
    private const val CURVE = "secp256r1"
    private const val SUBJECT = "CN=device"
  }
}
