package com.mapineda48.phonotrainer.core.testing.link

import com.mapineda48.phonotrainer.core.network.api.IncomingCall
import com.mapineda48.phonotrainer.core.network.api.IncomingCalls
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.ProbeKey
import java.io.IOException
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flow

/**
 * The phone's door with the computers that a test puts outside it. As the real one, it only hears those that hold one
 * of the keys it is listening with.
 */
class FakeIncomingCalls : IncomingCalls {
  private class Caller(val key: ByteArray, val transport: LinkTransport)

  private val callers = MutableStateFlow<List<Caller>>(emptyList())
  private val open = MutableStateFlow<List<ProbeKey>>(emptyList())

  /** The keys it listens with now; none while nobody listens. */
  val listening: StateFlow<List<ProbeKey>> = open

  /** Listening fails, as when another application holds the port. */
  @Volatile var broken: Boolean = false

  /** A computer that holds [key] calls over [transport], once, now or as soon as somebody listens with that key. */
  fun call(key: ByteArray, transport: LinkTransport) {
    synchronized(callers) { callers.value += Caller(key, transport) }
  }

  override fun listen(keys: List<ProbeKey>): Flow<IncomingCall> = flow {
    if (broken) throw IOException("The port is taken.")
    open.value = keys
    try {
      callers.collect { outside ->
        for (caller in outside) {
          val key = keys.find { it.bytes.contentEquals(caller.key) } ?: continue
          synchronized(callers) { callers.value -= caller }
          emit(IncomingCall(key.computer, caller.transport))
        }
      }
      awaitCancellation()
    } finally {
      open.value = emptyList()
    }
  }
}
