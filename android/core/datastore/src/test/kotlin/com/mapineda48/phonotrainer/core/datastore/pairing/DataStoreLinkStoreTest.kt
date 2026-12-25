package com.mapineda48.phonotrainer.core.datastore.pairing

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.datastore.credential.FakeAndroidKeyStore
import com.mapineda48.phonotrainer.core.datastore.credential.KeystoreCredentialCipher
import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.HostPort
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.domain.model.remote.Capabilities
import com.mapineda48.phonotrainer.core.domain.model.remote.PairGrant
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.LinkHello
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.io.File
import java.time.Instant
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * The pairing of the link on a real preferences file and the keystore cipher (docs/phone-link.md 3.7, 4.2): one write
 * that replaces whatever pairing there was, the discovery key only encrypted, and never half a pairing.
 */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class DataStoreLinkStoreTest {
  @get:Rule
  val folder = TemporaryFolder()

  private val scope = TestScope(UnconfinedTestDispatcher())
  private val dispatcher = UnconfinedTestDispatcher(scope.testScheduler)
  private val storeScope = CoroutineScope(dispatcher)
  private val file by lazy { File(folder.root, "pairing.preferences_pb") }
  private val dataStore: DataStore<Preferences> by lazy { PreferenceDataStoreFactory.create(scope = storeScope) { file } }
  private val cipher = KeystoreCredentialCipher()
  private val store by lazy { DataStoreLinkStore(dataStore, cipher, dispatcher) }
  private val old by lazy { DataStorePairingStore(dataStore, cipher, dispatcher) }

  private val pairedAt = Instant.parse("2026-12-25T09:00:00Z")
  private val pin = KeyPin.of(ByteArray(KeyPin.BYTES) { it.toByte() })
  private val secret = ByteArray(32) { ('a' + it % 26).code.toByte() }

  private fun grant(computer: String = "computer-one") = LinkGrant(
    DeviceId("dev_one"), ServerId(computer), LibraryId("lib_one"), "Study", secret.copyOf(),
  )

  private suspend fun save(grant: LinkGrant = grant(), usb: UsbAnswer = UsbAnswer.NOT_YET) =
    store.save(grant, pin, "phone_1", "Pixel test phone", pairedAt, usb)

  private val capabilities = Capabilities(
    linkDownloads = true, downloaderVersion = "2026.8.19", dialogueSeparation = true, renditions = false,
    phoneVideo = false, resumableUploads = false, recordCompare = false, maxUploadBytes = 4_000_000_000,
    maxChunkBytes = 8_388_608, maxLinkDurationS = 7_200, freeBytes = 120_000_000_000,
  )

  private fun hello(computer: String = "computer-one") = LinkHello(
    7, ServerId(computer), LibraryId("lib_two"), DeviceId("dev_one"), "Study upstairs", TransportKind.WIFI, capabilities,
  )

  @Before
  fun setUp() = FakeAndroidKeyStore.install()

  @After
  fun tearDown() {
    FakeAndroidKeyStore.uninstall()
    storeScope.cancel()
    scope.cancel()
  }

  @Test
  fun nothingIsPairedAtFirstAndUpdatesWriteNothing() = runTest(scope.testScheduler) {
    assertThat(store.current()).isNull()
    assertThat(store.discoveryKey()).isNull()

    store.recordSeen(pairedAt, hello())
    store.setOverUsb(UsbAnswer.YES)
    store.markSettled()

    assertThat(dataStore.data.first().asMap()).isEmpty()
  }

  @Test
  fun aPairingIsStoredWholeAndItsSecretOnlyEncrypted() = runTest(scope.testScheduler) {
    val grant = grant()
    val saved = save(grant, UsbAnswer.YES)

    assertThat(saved).isEqualTo(
      LinkRecord(
        ServerId("computer-one"), "Study", LibraryId("lib_one"), DeviceId("dev_one"), "Pixel test phone", pin, "phone_1",
        pairedAt, lastSeen = null, apiVersion = null, capabilities = null, overUsb = UsbAnswer.YES, settled = false,
      ),
    )
    assertThat(store.current()).isEqualTo(saved)
    assertThat(store.discoveryKey()).isEqualTo(secret)
    // The one that was given is wiped, and the file does not have it.
    assertThat(grant.discoveryKey.all { it == 0.toByte() }).isTrue()
    val raw = String(file.readBytes(), Charsets.ISO_8859_1)
    assertThat(raw).doesNotContain(String(secret, Charsets.ISO_8859_1))
    assertThat(raw).contains("computer-one")
  }

  @Test
  fun whatChangesIsStored() = runTest(scope.testScheduler) {
    save()
    val later = pairedAt.plusSeconds(60)

    store.recordSeen(later, hello())
    store.setOverUsb(UsbAnswer.ASK_EVERY_TIME)
    store.markSettled()

    val now = checkNotNull(store.current())
    assertThat(now.lastSeen).isEqualTo(later)
    assertThat(now.name).isEqualTo("Study upstairs")
    assertThat(now.libraryId).isEqualTo(LibraryId("lib_two"))
    assertThat(now.apiVersion).isEqualTo(7)
    assertThat(now.capabilities).isEqualTo(capabilities)
    assertThat(now.overUsb).isEqualTo(UsbAnswer.ASK_EVERY_TIME)
    assertThat(now.settled).isTrue()
  }

  @Test
  fun theLastWordsOfAnotherComputerChangeNothing() = runTest(scope.testScheduler) {
    save()

    store.recordSeen(pairedAt.plusSeconds(60), hello(computer = "computer-before"))

    assertThat(store.current()?.lastSeen).isNull()
    assertThat(store.current()?.name).isEqualTo("Study")
  }

  @Test
  fun aPairingTakesThePlaceOfTheOneWithTheOldApplicationAndNothingOfItIsLeft() = runTest(scope.testScheduler) {
    val before = PairGrant(
      DeviceId("dev_old"), "test-token-one".toCharArray(), ServerId("srv_old"), "Old", LibraryId("lib_one"), 6, 1, 0,
    )
    old.save(before, HostPort("192.0.2.10", 8000), "Pixel test phone", pairedAt, 0)
    assertThat(store.current()).isNull()

    save()

    assertThat(old.current()).isNull()
    assertThat(old.withDeviceKey { it.size }).isEqualTo(DeviceKeyResult.NotPaired)
    assertThat(store.discoveryKey()).isEqualTo(secret)
    assertThat(String(file.readBytes(), Charsets.ISO_8859_1)).doesNotContain("srv_old")
  }

  @Test
  fun aSecondPairingKeepsNothingOfTheFirst() = runTest(scope.testScheduler) {
    save(usb = UsbAnswer.YES)
    store.recordSeen(pairedAt.plusSeconds(60), hello())
    store.markSettled()

    val now = save(grant(computer = "computer-two"))

    assertThat(now.computerId).isEqualTo(ServerId("computer-two"))
    assertThat(now.lastSeen).isNull()
    assertThat(now.capabilities).isNull()
    assertThat(now.overUsb).isEqualTo(UsbAnswer.NOT_YET)
    assertThat(now.settled).isFalse()
  }

  @Test
  fun forgettingLeavesNothing() = runTest(scope.testScheduler) {
    save()

    store.clear()

    assertThat(store.current()).isNull()
    assertThat(store.discoveryKey()).isNull()
    assertThat(dataStore.data.first().asMap()).isEmpty()
  }

  @Test
  fun aKeystoreThatWasWipedLosesTheSecretAndNotTheRest() = runTest(scope.testScheduler) {
    save()
    cipher.forget()

    assertThat(store.discoveryKey()).isNull()
    assertThat(store.current()?.name).isEqualTo("Study")
  }

  @Test
  fun halfAPairingIsNoneAndAnUnknownAnswerIsNoAnswer() = runTest(scope.testScheduler) {
    save(usb = UsbAnswer.YES)

    dataStore.edit { it[stringPreferencesKey("link_over_usb")] = "WHAT_A_NEWER_APP_SAYS" }
    assertThat(store.current()?.overUsb).isEqualTo(UsbAnswer.NOT_YET)

    dataStore.edit { it.remove(stringPreferencesKey("link_key_alias")) }
    assertThat(store.current()).isNull()
    assertThat(store.discoveryKey()).isNull()
  }
}
