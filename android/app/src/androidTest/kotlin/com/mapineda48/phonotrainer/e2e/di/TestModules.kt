package com.mapineda48.phonotrainer.e2e.di

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.room.Room
import com.mapineda48.phonotrainer.core.common.di.ApplicationScope
import com.mapineda48.phonotrainer.core.common.di.DefaultDispatcher
import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.connectivity.ConnectivitySeamsModule
import com.mapineda48.phonotrainer.core.database.DatabaseModule
import com.mapineda48.phonotrainer.core.database.learning.LearningDatabase
import com.mapineda48.phonotrainer.core.database.library.LibraryDatabase
import com.mapineda48.phonotrainer.core.datastore.DataStoreModule
import com.mapineda48.phonotrainer.core.datastore.PairingPreferences
import com.mapineda48.phonotrainer.core.datastore.SettingsPreferences
import com.mapineda48.phonotrainer.core.domain.api.Clock
import com.mapineda48.phonotrainer.core.domain.spi.DiscoveryTransport
import com.mapineda48.phonotrainer.core.domain.spi.NetworkMonitor
import com.mapineda48.phonotrainer.core.network.NetworkPolicyModule
import com.mapineda48.phonotrainer.core.network.api.AddressPolicy
import com.mapineda48.phonotrainer.core.network.api.ComputerCallObserver
import com.mapineda48.phonotrainer.core.network.api.ComputerNetworkBinder
import com.mapineda48.phonotrainer.core.network.api.IncomingCalls
import com.mapineda48.phonotrainer.core.testing.TestClock
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import com.mapineda48.phonotrainer.core.testing.link.FakeIncomingCalls
import com.mapineda48.phonotrainer.di.ClockModule
import com.mapineda48.phonotrainer.di.CoroutinesModule
import dagger.Module
import dagger.Provides
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import dagger.hilt.testing.TestInstallIn
import java.io.File
import java.util.UUID
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.plus
import okhttp3.EventListener

// The one global set of test modules of architecture 21.5 (integrator-owned), with `FakeComputerModule` in its own
// file. Repositories stay real: the B1 stubs until their owners merge, the real implementations afterwards. A
// `@TestInstallIn` module applies to every test of this source set and cannot be uninstalled, so nothing here may fake
// a repository; a test that truly needs one uses a per-class `@UninstallModules` plus `@BindValue` and says why.

/**
 * Replaces `NetworkPolicyModule`: the release address policy plus loopback (architecture 21.5), and no network binding.
 * The release rules are not copied here but taken from `NetworkPolicyModule` itself, so every end-to-end test runs
 * under the cleartext confinement the release build has (architecture 5.2, X-AC6): an IPv4 literal in 10/8 (the
 * emulator's host alias 10.0.2.2 included), 172.16/12, 192.168/16 or 169.254/16, and nothing else but 127.0.0.1.
 * It also gives the client the test's [NetworkLedger], the OkHttp listener of every call that X-AC1's check reads.
 */
@Module
@TestInstallIn(components = [SingletonComponent::class], replaces = [NetworkPolicyModule::class])
object TestNetworkModule {
  @Provides
  fun addressPolicy(): AddressPolicy = ReleasePolicyPlusLoopback(NetworkPolicyModule.addressPolicy())

  @Provides
  fun networkBinder(): ComputerNetworkBinder = object : ComputerNetworkBinder {
    override fun bind(networkHandle: Long?) = Unit
  }

  @Provides
  @ComputerCallObserver
  fun callObserver(ledger: NetworkLedger): EventListener.Factory = ledger
}

/** [release] widened by exactly one address, the loopback one the in-process fake computer listens on. */
internal class ReleasePolicyPlusLoopback(private val release: AddressPolicy) : AddressPolicy {
  override fun allowsCandidate(host: String): Boolean = host == LOOPBACK || release.allowsCandidate(host)

  companion object {
    const val LOOPBACK = "127.0.0.1"
  }
}

/**
 * Replaces `ConnectivitySeamsModule`: a scripted network (Wi-Fi by default; inject [FakeNetworkMonitor] to switch to
 * offline or mobile only), [FakeDiscovery], which this test's fake computer answers, and [FakeIncomingCalls], the door
 * at which `LinkDesk` calls.
 */
@Module
@TestInstallIn(components = [SingletonComponent::class], replaces = [ConnectivitySeamsModule::class])
object TestConnectivitySeamsModule {
  @Provides
  @Singleton
  fun fakeNetworkMonitor(): FakeNetworkMonitor = FakeNetworkMonitor()

  @Provides
  fun networkMonitor(fake: FakeNetworkMonitor): NetworkMonitor = fake

  @Provides
  fun discovery(fake: FakeDiscovery): DiscoveryTransport = fake

  @Provides
  @Singleton
  fun fakeIncomingCalls(): FakeIncomingCalls = FakeIncomingCalls()

  @Provides
  fun incomingCalls(fake: FakeIncomingCalls): IncomingCalls = fake
}

/**
 * Replaces `DatabaseModule`: in-memory databases, fresh for every test. `learning.db` gets its `learning_id` from the
 * production callback (CR-01-A1), so each test's learning history is named as a real one is.
 */
@Module
@TestInstallIn(components = [SingletonComponent::class], replaces = [DatabaseModule::class])
object TestDatabaseModule {
  @Provides
  @Singleton
  fun libraryDatabase(@ApplicationContext context: Context): LibraryDatabase =
    Room.inMemoryDatabaseBuilder(context, LibraryDatabase::class.java).build()

  @Provides
  @Singleton
  fun learningDatabase(@ApplicationContext context: Context): LearningDatabase =
    Room.inMemoryDatabaseBuilder(context, LearningDatabase::class.java)
      .addCallback(LearningDatabase.LEARNING_ID_CALLBACK)
      .build()
}

/**
 * Replaces `CoroutinesModule`: the same application scope and dispatchers, but each test's scope is cancelled when the
 * test ends ([PerTestIsolation]). Every test builds a new Hilt component, and without this the scopes of earlier tests
 * would keep their singletons' work running (the sync engine's foreground session, for one) against closed fakes and
 * the current test's WorkManager.
 */
@Module
@TestInstallIn(components = [SingletonComponent::class], replaces = [CoroutinesModule::class])
object TestCoroutinesModule {
  @Provides
  @Singleton
  @ApplicationScope
  fun applicationScope(@DefaultDispatcher dispatcher: CoroutineDispatcher): CoroutineScope =
    PerTestIsolation.track(CoroutineScope(SupervisorJob() + dispatcher))

  @Provides
  @IoDispatcher
  fun ioDispatcher(): CoroutineDispatcher = Dispatchers.IO

  @Provides
  @DefaultDispatcher
  fun defaultDispatcher(): CoroutineDispatcher = Dispatchers.Default
}

/** Replaces `ClockModule`: a clock tests move by hand. */
@Module
@TestInstallIn(components = [SingletonComponent::class], replaces = [ClockModule::class])
object TestClockModule {
  @Provides
  @Singleton
  fun testClock(): TestClock = TestClock()

  @Provides
  fun clock(testClock: TestClock): Clock = testClock
}

/**
 * Replaces `DataStoreModule`: each test gets its own preference files, because every test builds a new Hilt
 * component and DataStore refuses two live instances on one file in a process; it also makes each test start from
 * the default settings.
 */
@Module
@TestInstallIn(components = [SingletonComponent::class], replaces = [DataStoreModule::class])
object TestDataStoreModule {
  @Provides
  @Singleton
  @SettingsPreferences
  fun settings(@ApplicationContext context: Context, @ApplicationScope scope: CoroutineScope): DataStore<Preferences> =
    store(context, scope, "settings")

  @Provides
  @Singleton
  @PairingPreferences
  fun pairing(@ApplicationContext context: Context, @ApplicationScope scope: CoroutineScope): DataStore<Preferences> =
    store(context, scope, "pairing")

  private fun store(context: Context, scope: CoroutineScope, name: String): DataStore<Preferences> {
    val dir = File(context.cacheDir, "e2e-datastore/${UUID.randomUUID()}")
    return PreferenceDataStoreFactory.create(scope = scope + Dispatchers.IO) { File(dir, "$name.preferences_pb") }
  }
}
