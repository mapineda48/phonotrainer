package com.mapineda48.phonotrainer.core.connectivity.platform

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.TetheringInterface
import android.net.TetheringManager
import android.os.Build
import androidx.annotation.RequiresApi
import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.door.UsbNetwork
import dagger.hilt.android.qualifiers.ApplicationContext
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.SocketException
import javax.inject.Inject
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.transformLatest

/** The network that USB tethering makes with the computer at the other end of the cable (docs/phone-link.md 5.2). */
internal interface UsbTethering {
  /** That network while it is there. The first value comes at once. */
  val network: Flow<UsbNetwork?>
}

/**
 * [UsbTethering] from what the system says it is sharing, never from a name alone: a USB network card, or the phone's
 * hotspot, are interfaces too. From Android 16 on the system says which kind each one is. Before, it only gives their
 * names, and those of USB are told by the pattern that Android itself configures.
 */
internal class AndroidUsbTethering(
  private val context: Context,
  private val io: CoroutineDispatcher,
  private val log: PhonoLog,
  private val networkOf: (String) -> UsbNetwork?,
) : UsbTethering {
  @Inject
  constructor(
    @ApplicationContext context: Context,
    @IoDispatcher io: CoroutineDispatcher,
    log: PhonoLog,
  ) : this(context, io, log, ::networkOfInterface)

  override val network: Flow<UsbNetwork?> get() = usbNetwork(shared().conflate(), networkOf).flowOn(io)

  private fun shared(): Flow<Set<String>> {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA) {
      val manager = context.getSystemService(TetheringManager::class.java)
      if (manager != null) return sharedByKind(manager)
    }
    return sharedByName()
  }

  @RequiresApi(Build.VERSION_CODES.BAKLAVA)
  private fun sharedByKind(manager: TetheringManager): Flow<Set<String>> = callbackFlow {
    val callback = object : TetheringManager.TetheringEventCallback {
      override fun onTetheredInterfacesChanged(interfaces: Set<TetheringInterface>) {
        trySend(interfaces.filter { it.type in USB_KINDS }.mapTo(HashSet()) { it.`interface` })
      }
    }
    trySend(emptySet())
    val registered = attempt { manager.registerTetheringEventCallback(Runnable::run, callback) }
    awaitClose { if (registered) attempt { manager.unregisterTetheringEventCallback(callback) } }
  }

  // Exported, because the sender is the system's network process, which a private receiver would not hear. Nobody else
  // can send it: it is one of the broadcasts that the system protects.
  @SuppressLint("UnspecifiedRegisterReceiverFlag")
  private fun sharedByName(): Flow<Set<String>> = callbackFlow {
    val receiver = object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        trySend(usbNames(intent.getStringArrayListExtra(EXTRA_SHARED).orEmpty()))
      }
    }
    trySend(emptySet())
    val registered = attempt {
      val filter = IntentFilter(ACTION_TETHER_STATE_CHANGED)
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        context.registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED)
      } else {
        context.registerReceiver(receiver, filter)
      }
    }
    awaitClose { if (registered) attempt { context.unregisterReceiver(receiver) } }
  }

  /** Without this the phone has no USB network, and the rest goes on. */
  private fun attempt(call: () -> Unit): Boolean = try {
    call()
    true
  } catch (e: RuntimeException) {
    log.e("connectivity.tethering_unknown", e)
    false
  }

  companion object {
    /** `TETHERING_USB` and `TETHERING_NCM`: only the one for Wi-Fi is public, but what the system gives is these. */
    private val USB_KINDS = setOf(1, 4)

    /** `ConnectivityManager.ACTION_TETHER_STATE_CHANGED` and its `EXTRA_ACTIVE_TETHER`, which are not public. */
    const val ACTION_TETHER_STATE_CHANGED: String = "android.net.conn.TETHER_STATE_CHANGED"
    const val EXTRA_SHARED: String = "tetherArray"

    /** Android's `config_tether_usb_regexs` and `config_tether_ncm_regexs`. */
    private val USB_NAME = Regex("^(usb|rndis|ncm)[0-9]+$")

    fun usbNames(shared: List<String>): Set<String> = shared.filterTo(HashSet(), USB_NAME::matches)
  }
}

private fun networkOfInterface(name: String): UsbNetwork? = try {
  NetworkInterface.getByName(name)?.takeIf { it.isUp }?.interfaceAddresses.orEmpty().firstNotNullOfOrNull { found ->
    (found.address as? Inet4Address)?.takeIf { it.isSiteLocalAddress }
      ?.let { UsbNetwork(it, found.networkPrefixLength.toInt()) }
  }
} catch (_: SocketException) {
  null
}

private val ADDRESS_SOON: Duration = 500.milliseconds
private val ADDRESS_AGAIN: Duration = 5.seconds

/**
 * The network of the interfaces that are [shared] by USB, as [read] finds it. The address can come a little after the
 * interface, and nothing announces it, so it is read again while the interface is there.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal fun usbNetwork(shared: Flow<Set<String>>, read: (String) -> UsbNetwork?): Flow<UsbNetwork?> =
  shared.distinctUntilChanged().transformLatest { names ->
    if (names.isEmpty()) emit(null)
    while (names.isNotEmpty()) {
      val network = names.firstNotNullOfOrNull(read)
      emit(network)
      delay(if (network == null) ADDRESS_SOON else ADDRESS_AGAIN)
    }
  }.distinctUntilChanged()
