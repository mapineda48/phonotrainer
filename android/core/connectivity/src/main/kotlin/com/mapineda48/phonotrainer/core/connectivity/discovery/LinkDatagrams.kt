package com.mapineda48.phonotrainer.core.connectivity.discovery

import com.mapineda48.phonotrainer.core.connectivity.pairing.hmacSha256
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.time.Duration
import java.time.Instant
import java.util.Base64

/** A computer's question whether this phone is here, whose tag fits one of the phone's keys. */
internal class LinkProbe(val nonce: ByteArray, val sentAt: Instant)

/**
 * The datagrams with which the computer finds the phone (docs/phone-link.md 6.1), and the probe the phone sends the
 * other way through ngrok (7.2). Numbers are big-endian; the tag is the first half of an HMAC-SHA256 of what precedes
 * it. The key is the discovery key of a pairing, or `Kprobe` while pairing.
 *
 * To whatever does not fit, the phone answers nothing: that is why these functions return null and never say why.
 */
internal object LinkDatagrams {
  const val PROBE_BYTES: Int = 45
  const val HERE_BYTES: Int = 39
  const val NONCE_BYTES: Int = 16

  /** How far from the phone's clock a probe may be: a recorded one is useless afterwards. */
  val TOLERANCE: Duration = Duration.ofHours(1)

  private const val TAG_BYTES = 16
  private const val PROBE: Byte = 1
  private const val HERE: Byte = 2
  private const val REMOTE_PROBE: Byte = 3
  private const val MAX_PORT = 0xffff
  private val MAGIC = "PTL1".toByteArray(Charsets.US_ASCII)

  /** The probe in [datagram] if it was made with [key] less than an hour from [now]. [SeenProbes] is asked next. */
  fun readProbe(datagram: ByteArray, key: ByteArray, now: Instant): LinkProbe? {
    if (datagram.size != PROBE_BYTES) return null
    val content = datagram.copyOf(PROBE_BYTES - TAG_BYTES)
    if (!MessageDigest.isEqual(tag(key, content), datagram.copyOfRange(content.size, PROBE_BYTES))) return null
    if (!content.copyOf(MAGIC.size).contentEquals(MAGIC) || content[MAGIC.size] != PROBE) return null
    val fields = ByteBuffer.wrap(content, MAGIC.size + 1, NONCE_BYTES + Long.SIZE_BYTES)
    val nonce = ByteArray(NONCE_BYTES).also(fields::get)
    // As a number and not as a time: the field can hold seconds that no Instant can.
    val seconds = fields.long
    if (seconds !in now.epochSecond - TOLERANCE.seconds..now.epochSecond + TOLERANCE.seconds) return null
    return LinkProbe(nonce, Instant.ofEpochSecond(seconds))
  }

  /** The answer to [probe]: this phone is listening on TCP [port]. */
  fun here(probe: LinkProbe, port: Int, key: ByteArray): ByteArray {
    require(port in 1..MAX_PORT) { "not a port: $port" }
    val content = ByteBuffer.allocate(HERE_BYTES - TAG_BYTES)
      .put(MAGIC).put(HERE).put(probe.nonce).putShort(port.toShort()).array()
    return content + tag(key, content)
  }

  /** The `X-Link` header with which the phone calls through ngrok; [nonce] is random and new each time. */
  fun remoteProbe(nonce: ByteArray, now: Instant, key: ByteArray): String {
    require(nonce.size == NONCE_BYTES) { "A nonce has $NONCE_BYTES bytes." }
    val content = ByteBuffer.allocate(PROBE_BYTES - TAG_BYTES)
      .put(MAGIC).put(REMOTE_PROBE).put(nonce).putLong(now.epochSecond).array()
    return Base64.getUrlEncoder().withoutPadding().encodeToString(content + tag(key, content))
  }

  private fun tag(key: ByteArray, content: ByteArray): ByteArray = hmacSha256(key, content).copyOf(TAG_BYTES)
}

/**
 * The probes answered already: one that comes again was recorded by somebody (docs/phone-link.md 6.1). Only probes
 * whose tag fits get here, so nobody else can fill it, and each is forgotten when its time alone is enough to refuse it.
 */
internal class SeenProbes {
  private val seen = HashMap<ByteBuffer, Instant>()

  /** Whether [probe] is the first with its nonce, which is remembered from now on. */
  @Synchronized
  fun isNew(probe: LinkProbe, now: Instant): Boolean {
    seen.values.removeAll { sentAt -> sentAt < now - LinkDatagrams.TOLERANCE }
    return seen.putIfAbsent(ByteBuffer.wrap(probe.nonce.copyOf()), probe.sentAt) == null
  }
}
