package com.mapineda48.phonotrainer.core.datastore.pairing

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.byteArrayPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.datastore.PairingPreferences
import com.mapineda48.phonotrainer.core.datastore.credential.CredentialCipher
import com.mapineda48.phonotrainer.core.datastore.credential.CredentialUnreadableException
import com.mapineda48.phonotrainer.core.datastore.credential.SealedCredential
import com.mapineda48.phonotrainer.core.datastore.dataOrEmpty
import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.LinkHello
import java.time.Instant
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext

/**
 * [LinkStore] over `pairing.preferences_pb`. Its keys have names of their own, so the old store does not take this
 * pairing for one of its own, nor the other way round. A file without any of the fields that make a pairing reads as
 * "not paired".
 */
@Singleton
class DataStoreLinkStore @Inject constructor(
  @param:PairingPreferences private val store: DataStore<Preferences>,
  private val cipher: CredentialCipher,
  @param:IoDispatcher private val io: CoroutineDispatcher,
) : LinkStore {
  override val link: Flow<LinkRecord?> = store.dataOrEmpty().map { it.toRecord() }.distinctUntilChanged()

  override suspend fun current(): LinkRecord? = link.first()

  override suspend fun save(
    grant: LinkGrant,
    computerPin: KeyPin,
    keyAlias: String,
    deviceName: String,
    pairedAt: Instant,
    overUsb: UsbAnswer,
  ): LinkRecord {
    val sealed = try {
      withContext(io) { cipher.seal(grant.discoveryKey) }
    } finally {
      grant.discoveryKey.fill(0)
    }
    val written = store.edit {
      it.clear()
      it[COMPUTER_ID] = grant.computerId.value
      it[NAME] = grant.name
      it[LIBRARY_ID] = grant.libraryId.value
      it[DEVICE_ID] = grant.deviceId.value
      it[DEVICE_NAME] = deviceName
      it[COMPUTER_PIN] = computerPin.toBytes()
      it[KEY_ALIAS] = keyAlias
      it[PAIRED_AT] = pairedAt.toEpochMilli()
      it[OVER_USB] = overUsb.name
      it[SETTLED] = false
      it[DISCOVERY_KEY] = sealed.ciphertext
      it[DISCOVERY_KEY_IV] = sealed.iv
    }
    return checkNotNull(written.toRecord()) { "every field was written" }
  }

  override suspend fun discoveryKey(): ByteArray? {
    val preferences = store.dataOrEmpty().first()
    if (preferences.toRecord() == null) return null
    val sealed = SealedCredential(
      ciphertext = preferences[DISCOVERY_KEY] ?: return null,
      iv = preferences[DISCOVERY_KEY_IV] ?: return null,
    )
    return try {
      withContext(io) { cipher.open(sealed) }
    } catch (_: CredentialUnreadableException) {
      null
    }
  }

  override suspend fun recordSeen(at: Instant, hello: LinkHello) = editPaired {
    // A session with the computer this phone was paired with before may end after the new pairing is stored.
    if (it[COMPUTER_ID] == hello.computerId.value) {
      it[LAST_SEEN] = at.toEpochMilli()
      it[NAME] = hello.name
      it[LIBRARY_ID] = hello.libraryId.value
      it[API_VERSION] = hello.apiVersion
      it.writeCapabilities(hello.capabilities)
    }
  }

  override suspend fun setOverUsb(answer: UsbAnswer) = editPaired { it[OVER_USB] = answer.name }

  override suspend fun markSettled() = editPaired { it[SETTLED] = true }

  override suspend fun clear() {
    store.edit { it.clear() }
    withContext(io) { cipher.forget() }
  }

  private suspend fun editPaired(change: (MutablePreferences) -> Unit) {
    store.edit { preferences -> if (preferences.toRecord() != null) change(preferences) }
  }

  private companion object Keys {
    val COMPUTER_ID = stringPreferencesKey("link_computer_id")
    val NAME = stringPreferencesKey("link_name")
    val LIBRARY_ID = stringPreferencesKey("link_library_id")
    val DEVICE_ID = stringPreferencesKey("link_device_id")
    val DEVICE_NAME = stringPreferencesKey("link_device_name")
    val COMPUTER_PIN = byteArrayPreferencesKey("link_computer_pin")
    val KEY_ALIAS = stringPreferencesKey("link_key_alias")
    val PAIRED_AT = longPreferencesKey("link_paired_at_ms")
    val LAST_SEEN = longPreferencesKey("link_last_seen_ms")
    val API_VERSION = intPreferencesKey("link_api_version")
    val OVER_USB = stringPreferencesKey("link_over_usb")
    val SETTLED = booleanPreferencesKey("link_settled")
    val DISCOVERY_KEY = byteArrayPreferencesKey("link_discovery_key")
    val DISCOVERY_KEY_IV = byteArrayPreferencesKey("link_discovery_key_iv")

    fun Preferences.toRecord(): LinkRecord? {
      return LinkRecord(
        computerId = ServerId(this[COMPUTER_ID] ?: return null),
        name = this[NAME] ?: return null,
        libraryId = LibraryId(this[LIBRARY_ID] ?: return null),
        deviceId = DeviceId(this[DEVICE_ID] ?: return null),
        deviceName = this[DEVICE_NAME] ?: return null,
        computerPin = KeyPin.of(this[COMPUTER_PIN]?.takeIf { it.size == KeyPin.BYTES } ?: return null),
        keyAlias = this[KEY_ALIAS] ?: return null,
        pairedAt = Instant.ofEpochMilli(this[PAIRED_AT] ?: return null),
        lastSeen = this[LAST_SEEN]?.let(Instant::ofEpochMilli),
        apiVersion = this[API_VERSION],
        capabilities = readCapabilities(),
        // An answer this app does not know is no answer: it asks.
        overUsb = UsbAnswer.entries.find { it.name == this[OVER_USB] } ?: UsbAnswer.NOT_YET,
        settled = this[SETTLED] ?: false,
      )
    }
  }
}
