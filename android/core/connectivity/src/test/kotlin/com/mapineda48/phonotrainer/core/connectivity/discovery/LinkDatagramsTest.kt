package com.mapineda48.phonotrainer.core.connectivity.discovery

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.connectivity.pairing.hmacSha256
import com.mapineda48.phonotrainer.core.connectivity.support.LinkVector
import java.nio.ByteBuffer
import java.time.Duration
import java.time.Instant
import java.util.Base64
import org.junit.Assert.assertThrows
import org.junit.Test

/** The probe, its answer and the remote probe against the vectors both sides share (docs/phone-link.md 6.1, 7.2). */
class LinkDatagramsTest {
  private val vector = LinkVector.datagrams().first()
  private val key = vector.bytes("key")
  private val probe = vector.bytes("probe")
  private val sent = Instant.ofEpochSecond(vector.number("seconds"))

  @Test
  fun everyVectorGivesTheSameResults() {
    LinkVector.datagrams().forEach { vector ->
      val key = vector.bytes("key")
      val sentAt = Instant.ofEpochSecond(vector.number("seconds"))

      val probe = checkNotNull(LinkDatagrams.readProbe(vector.bytes("probe"), key, sentAt)) { "$vector" }
      val here = LinkDatagrams.here(probe, vector.number("port").toInt(), key)
      val remote = LinkDatagrams.remoteProbe(vector.bytes("nonce"), sentAt, key)

      assertThat(probe.nonce).isEqualTo(vector.bytes("nonce"))
      assertThat(probe.sentAt).isEqualTo(sentAt)
      assertWithMessage("$vector: here").that(here).isEqualTo(vector.bytes("here"))
      assertWithMessage("$vector: remote").that(Base64.getUrlDecoder().decode(remote))
        .isEqualTo(vector.bytes("remote_probe"))
      assertThat(remote).doesNotContain("=")
    }
  }

  @Test
  fun aProbeOfAnotherKeyIsNotForThisPhone() {
    val strangers = LinkVector.datagrams().last().bytes("key")

    assertThat(LinkDatagrams.readProbe(probe, strangers, sent)).isNull()
  }

  @Test
  fun aProbeWithAnyByteChangedIsNone() {
    for (index in probe.indices) {
      val changed = probe.copyOf().also { it[index] = (it[index].toInt() xor 1).toByte() }
      assertWithMessage("byte $index").that(LinkDatagrams.readProbe(changed, key, sent)).isNull()
    }
    assertThat(LinkDatagrams.readProbe(probe.copyOf(44), key, sent)).isNull()
    assertThat(LinkDatagrams.readProbe(probe + 0, key, sent)).isNull()
    assertThat(LinkDatagrams.readProbe(ByteArray(0), key, sent)).isNull()
  }

  /** The kind is under the tag, so what was heard on one way does not serve on the other. */
  @Test
  fun theOtherDatagramsAreNoProbes() {
    assertThat(LinkDatagrams.readProbe(vector.bytes("remote_probe"), key, sent)).isNull()
    assertThat(LinkDatagrams.readProbe(vector.bytes("here"), key, sent)).isNull()
  }

  @Test
  fun aProbeServesForAnHourOnEitherSide() {
    val hour = Duration.ofHours(1)
    val second = Duration.ofSeconds(1)

    assertThat(LinkDatagrams.readProbe(probe, key, sent + hour)).isNotNull()
    assertThat(LinkDatagrams.readProbe(probe, key, sent - hour)).isNotNull()
    assertThat(LinkDatagrams.readProbe(probe, key, sent + hour + second)).isNull()
    assertThat(LinkDatagrams.readProbe(probe, key, sent - hour - second)).isNull()
  }

  @Test
  fun aTimeNoClockCanShowIsRefusedLikeAnyOther() {
    listOf(Long.MAX_VALUE, Long.MIN_VALUE, -1L).forEach { seconds ->
      val content = probe.copyOf(29)
      ByteBuffer.wrap(content).putLong(21, seconds)
      val signed = content + hmacSha256(key, content).copyOf(16)

      assertWithMessage("$seconds").that(LinkDatagrams.readProbe(signed, key, sent)).isNull()
    }
  }

  @Test
  fun anAnswerNamesARealPort() {
    val read = checkNotNull(LinkDatagrams.readProbe(probe, key, sent))

    listOf(0, -1, 65_536).forEach { port ->
      assertThrows(IllegalArgumentException::class.java) { LinkDatagrams.here(read, port, key) }
    }
  }

  @Test
  fun aProbeIsAnsweredOnce() {
    val seen = SeenProbes()
    val read = checkNotNull(LinkDatagrams.readProbe(probe, key, sent))
    val again = checkNotNull(LinkDatagrams.readProbe(probe, key, sent))

    assertThat(seen.isNew(read, sent)).isTrue()
    assertThat(seen.isNew(again, sent)).isFalse()
    assertThat(seen.isNew(LinkProbe(ByteArray(16), sent), sent)).isTrue()
  }

  /** As long as its time would let it pass, it is remembered, however late or early the computer's clock is. */
  @Test
  fun aProbeIsRememberedWhileItsTimeIsGood() {
    val seen = SeenProbes()
    val ahead = LinkProbe(ByteArray(16) { 1 }, sent + LinkDatagrams.TOLERANCE)

    assertThat(seen.isNew(ahead, sent)).isTrue()

    assertThat(seen.isNew(ahead, sent + LinkDatagrams.TOLERANCE.multipliedBy(2))).isFalse()
  }
}
