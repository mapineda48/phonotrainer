package com.mapineda48.phonotrainer.core.network.channel

import app.cash.turbine.test
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.remote.ChannelEvent
import com.mapineda48.phonotrainer.core.network.link.LinkTimings
import com.mapineda48.phonotrainer.core.network.support.LinkStack
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import java.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Test

/** The events as lines of the link (docs/phone-link.md 3.4): the same messages as the WebSocket's, one per line. */
internal class LineJobChannelTest {
  private val computer = LinkComputer()
  private val lines = computer.events()
  private var stack = LinkStack()

  @After
  fun close() {
    stack.close()
    computer.close()
  }

  @Test
  fun eachLineIsTheEventTheSocketWouldHaveBrought() = runBlocking<Unit> {
    connect()

    stack.channel.open().test(timeout = 5.seconds) {
      lines.send(HELLO)
      lines.send("""{"type": "snapshot", "library_id": "lib_1", "jobs": []}""")
      lines.send(DELETED)

      assertThat(awaitItem()).isInstanceOf(ChannelEvent.Hello::class.java)
      assertThat((awaitItem() as ChannelEvent.Snapshot).jobs).isEmpty()
      assertThat(awaitItem()).isEqualTo(ChannelEvent.Deleted(JobId(JOB_ID)))
      cancelAndIgnoreRemainingEvents()
    }
    assertThat(computer.requests.last().url.encodedPath).isEqualTo("/api/phone/events")
  }

  @Test
  fun linesThatAreNoEventForThisAppAreSkipped() = runBlocking<Unit> {
    connect()
    lines.send("""{"type":"alive"}""")
    lines.send("""{"type": "from a newer computer"}""")
    lines.send("""{"type": "deleted", "id": "../../etc"}""")
    lines.send("not JSON")
    lines.send("")
    lines.sendRaw(DELETED + "\r\n")

    val event = withTimeout(5_000) { stack.channel.open().first() }

    assertThat(event).isEqualTo(ChannelEvent.Deleted(JobId(JOB_ID)))
  }

  /** Bytes come as the network cuts them, also in the middle of a character. */
  @Test
  fun aLineMayComeInPiecesAndSeveralAtOnce() = runBlocking<Unit> {
    connect()

    stack.channel.open().test(timeout = 5.seconds) {
      lines.sendRaw(DELETED.take(10))
      delay(50)
      expectNoEvents()
      lines.sendRaw(DELETED.drop(10) + "\n" + DELETED + "\n" + DELETED.take(3))
      awaitItem()
      awaitItem()
      expectNoEvents()
      lines.sendRaw(DELETED.drop(3) + "\n")
      awaitItem()
      cancelAndIgnoreRemainingEvents()
    }
  }

  @Test
  fun aChannelTheComputerEndsIsLostAndItsHalfLineIsNoEvent() = runBlocking<Unit> {
    connect()
    lines.sendRaw(DELETED)
    lines.end()

    assertThat(failure()).isInstanceOf(ChannelLostException::class.java)
  }

  @Test
  fun aRefusedChannelIsLost() = runBlocking<Unit> {
    connect()
    computer.on(LinkComputer.EVENTS) { computer.json("""{"detail": "removed", "code": "device_revoked"}""", 403) }

    val failure = failure()

    assertThat(failure).isInstanceOf(ChannelLostException::class.java)
    assertThat(failure?.message).contains("403")
  }

  @Test
  fun aChannelThatFallsSilentIsLost() = runBlocking<Unit> {
    connect(LinkTimings(eventSilence = Duration.ofMillis(300)))
    lines.send(DELETED)

    assertThat(failure()).isInstanceOf(ChannelLostException::class.java)
  }

  @Test
  fun withoutASessionThereIsNoChannel() = runBlocking<Unit> {
    assertThat(failure()).isInstanceOf(ChannelLostException::class.java)
  }

  @Test
  fun aLineWithoutAnEndIsGivenUpAtItsCap() = runBlocking<Unit> {
    connect()
    repeat((LineJobChannel.MAX_LINE_BYTES / CHUNK).toInt() + 1) { lines.sendRaw("x".repeat(CHUNK)) }

    val failure = failure()

    assertThat(failure).isInstanceOf(ChannelLostException::class.java)
    assertThat(failure?.message).contains("more than a line may have")
  }

  /** Whoever stops listening ends the request, and with it the wait for the next line. */
  @Test
  fun theRequestEndsWithItsListener() = runBlocking<Unit> {
    connect()
    lines.send(DELETED)

    withTimeout(5_000) { stack.channel.open().take(1).toList() }

    withTimeout(5_000) { while (lines.listeners > 0) delay(10) }
    // The session goes on: the same channel can be opened again on it.
    lines.send(DELETED)
    withTimeout(5_000) { stack.channel.open().first() }
    assertThat(computer.requests.map { it.connectionIndex }.toSet()).containsExactly(0)
  }

  /**
   * The request ends a moment before its reader is cancelled. It took luck to see it, once in some hundreds, so it is
   * tried many times.
   */
  @Test
  fun whoStopsListeningIsNotToldThatTheChannelWasLost() = runBlocking<Unit> {
    connect()

    repeat(TIMES) {
      lines.send(DELETED)
      withTimeout(5_000) { stack.channel.open().take(1).toList() }
      withTimeout(5_000) { while (lines.listeners > 0) delay(1) }
    }
  }

  private suspend fun connect(timings: LinkTimings = LinkTimings()) {
    if (timings != LinkTimings()) {
      stack.close()
      stack = LinkStack(timings = timings)
    }
    stack.connect(computer, DialedTransport(computer))
  }

  private suspend fun failure(): Throwable? =
    withTimeout(20_000) { runCatching { stack.channel.open().toList() }.exceptionOrNull() }

  private companion object {
    const val JOB_ID = "20261225-100000-abcd"
    const val DELETED = """{"type": "deleted", "id": "$JOB_ID"}"""
    const val HELLO = """{"type": "hello", "server_id": "srv_1", "library_id": "lib_1", "api_version": 8}"""
    const val CHUNK = 1_000_000
    const val TIMES = 200
  }
}
