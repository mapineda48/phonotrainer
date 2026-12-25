package com.mapineda48.phonotrainer.core.network.api

import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

/** The ways to the computer, the best one first (docs/phone-link.md 3.5). */
enum class TransportKind {
  USB,
  WIFI,
  REMOTE,
  ;

  fun isBetterThan(other: TransportKind): Boolean = ordinal < other.ordinal
}

/**
 * A way to get a stream of bytes to the computer, whichever side opens it: over USB and Wi-Fi the computer dials and
 * the phone accepts, over the remote way the phone dials (docs/phone-link.md 5.2, 6.1, 7.2). A transport is never
 * trusted: the session encrypts and recognizes the computer by itself (3).
 */
interface LinkTransport {
  val kind: TransportKind

  /**
   * Waits for the stream. A session asks once in its life; another session needs another stream. How long it is worth
   * waiting is the transport's to know, and it gives up with an [IOException]. Cancelled, it closes whatever it had
   * opened: nobody else has it yet.
   */
  suspend fun stream(): LinkStream
}

/**
 * Bytes in both directions, in order. [input] and [output] are used from different threads at once, and [close] from
 * any thread: it ends both and must wake a read or a write that is waiting, because nothing else can interrupt one.
 */
interface LinkStream : Closeable {
  val input: InputStream
  val output: OutputStream
}
