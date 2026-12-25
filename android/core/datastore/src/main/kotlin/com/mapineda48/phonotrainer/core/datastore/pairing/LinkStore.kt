package com.mapineda48.phonotrainer.core.datastore.pairing

import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.domain.model.remote.Capabilities
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.LinkHello
import java.time.Instant
import kotlinx.coroutines.flow.Flow

/**
 * The computer this phone is paired with (docs/phone-link.md 4.2), without secrets: the phone's private key is in the
 * Android Keystore under [keyAlias], and the discovery key is given by [LinkStore.discoveryKey] alone. There is no
 * address: the computer is the one that calls.
 */
data class LinkRecord(
  val computerId: ServerId,
  /** As the computer wrote it: whoever shows it cleans it. */
  val name: String,
  val libraryId: LibraryId,
  /** This phone, as the computer knows it. */
  val deviceId: DeviceId,
  val deviceName: String,
  /** The key the computer must show in every session. */
  val computerPin: KeyPin,
  /** The key this phone shows to it. */
  val keyAlias: String,
  val pairedAt: Instant,
  val lastSeen: Instant?,
  /** What the computer said in its last `hello`; null until the first. */
  val apiVersion: Int?,
  val capabilities: Capabilities?,
  val overUsb: UsbAnswer,
  /** Whether the library on this phone was already put in the name of this computer ([LinkStore.markSettled]). */
  val settled: Boolean,
)

/**
 * The pairing of the new link, in the same file as the old one ([PairingStore]), so that one write replaces one with
 * the other and the phone is never paired with two computers, or with none half-way. Never backed up.
 */
interface LinkStore {
  /** The paired computer, or null; emits on every change. */
  val link: Flow<LinkRecord?>

  suspend fun current(): LinkRecord?

  /**
   * Stores a pairing that ended well, not settled yet, in the place of whatever pairing there was, old or new. The
   * discovery key is stored encrypted, and wiped from [grant] before this returns, whether or not it was stored.
   *
   * @throws java.io.IOException when the file cannot be written.
   * @throws java.security.GeneralSecurityException or [java.security.ProviderException] when the keystore cannot encrypt.
   */
  suspend fun save(
    grant: LinkGrant,
    computerPin: KeyPin,
    keyAlias: String,
    deviceName: String,
    pairedAt: Instant,
    overUsb: UsbAnswer,
  ): LinkRecord

  /**
   * The secret that recognizes the computer's probes, for the caller to wipe. Null when no computer is paired, and
   * also when the phone can no longer read it (its keystore was wiped): then it has to pair again.
   */
  suspend fun discoveryKey(): ByteArray?

  /**
   * There was a session until [at]. [hello] is what the computer said when it began; one of another computer, paired
   * before, changes nothing.
   */
  suspend fun recordSeen(at: Instant, hello: LinkHello)

  suspend fun setOverUsb(answer: UsbAnswer)

  /** The clips and requests on this phone belong now to the paired computer, or to none. */
  suspend fun markSettled()

  /** Forgets the computer. The key under [LinkRecord.keyAlias] is the caller's to delete. */
  suspend fun clear()
}
