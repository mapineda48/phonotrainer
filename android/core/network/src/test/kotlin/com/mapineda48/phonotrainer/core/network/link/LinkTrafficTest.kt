package com.mapineda48.phonotrainer.core.network.link

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.remote.ChannelEvent
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.channel.ChannelLostException
import com.mapineda48.phonotrainer.core.network.http.GuardedException
import com.mapineda48.phonotrainer.core.network.http.LinkHttp
import com.mapineda48.phonotrainer.core.network.http.Profile
import com.mapineda48.phonotrainer.core.network.http.SessionOverException
import com.mapineda48.phonotrainer.core.network.http.await
import com.mapineda48.phonotrainer.core.network.support.LinkStack
import com.mapineda48.phonotrainer.core.network.support.TlsLibrary
import com.mapineda48.phonotrainer.core.network.support.awaitState
import com.mapineda48.phonotrainer.core.testing.link.DialedTransport
import com.mapineda48.phonotrainer.core.testing.link.LinkComputer
import java.io.IOException
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import mockwebserver3.MockResponse
import mockwebserver3.MockResponseBody
import mockwebserver3.SocketEffect
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okio.BufferedSink
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** What a session carries, and how it ends (docs/phone-link.md 3.3, 3.4): one stream, never a second. */
@RunWith(Parameterized::class)
internal class LinkTrafficTest(private val library: TlsLibrary) {
  private val computer = LinkComputer()
  private val transport = DialedTransport(computer)

  @After
  fun close() = computer.close()

  /** Each needs the others to be under way: over a connection that served one at a time, none would end. */
  @Test
  fun theEventsADownloadAndAnUploadShareTheOneConnection() = runBlocking<Unit> {
    LinkStack(library).use { stack ->
      val lines = computer.events()
      val uploaded = CountDownLatch(1)
      computer.on(DOWNLOAD) {
        streamed { sink ->
          sink.write(ByteArray(HALF))
          sink.flush()
          check(uploaded.await(10, TimeUnit.SECONDS)) { "The upload did not get through." }
          sink.write(ByteArray(HALF))
        }
      }
      computer.on(UPLOAD) {
        uploaded.countDown()
        computer.json("{}")
      }
      val session = stack.connect(computer, transport)
      val events = Channel<ChannelEvent>(Channel.UNLIMITED)
      val listening = launch(Dispatchers.IO) { stack.channel.open().collect(events::send) }
      lines.send(DELETED)
      withTimeout(5_000) { events.receive() }

      val firstHalf = CompletableDeferred<Unit>()
      val download = async(Dispatchers.IO) {
        session.http.client(Profile.DOWNLOAD).newCall(LinkHttp.request(DOWNLOAD).build()).await().use { response ->
          val source = response.body.source()
          source.skip(HALF.toLong())
          firstHalf.complete(Unit)
          HALF + source.readByteArray().size
        }
      }
      withTimeout(10_000) { firstHalf.await() }
      val upload = LinkHttp.request(UPLOAD).put(ByteArray(2 * HALF).toRequestBody()).build()
      val stored = withTimeout(10_000) { session.http.client(Profile.UPLOAD).newCall(upload).await().use { it.code } }

      assertThat(stored).isEqualTo(200)
      assertThat(withTimeout(10_000) { download.await() }).isEqualTo(2 * HALF)
      lines.send(DELETED)
      assertThat(withTimeout(5_000) { events.receive() }).isInstanceOf(ChannelEvent.Deleted::class.java)
      listening.cancel()

      assertThat(computer.requests.map { it.connectionIndex }.toSet()).containsExactly(0)
      assertThat(computer.requests.single { it.url.encodedPath == UPLOAD }.bodySize).isEqualTo(2L * HALF)
      assertThat(transport.asked).isEqualTo(1)
      assertThat(session.state.value).isEqualTo(LinkState.OPEN)
    }
  }

  @Test
  fun manyRequestsAtOnceNeverAskForASecondStream() = runBlocking<Unit> {
    LinkStack(library).use { stack ->
      computer.on(DOWNLOAD) { computer.json("{}") }
      val session = stack.connect(computer, transport)

      val codes = (1..100).map {
        async { session.http.client(Profile.API).newCall(LinkHttp.request(DOWNLOAD).build()).await().use { it.code } }
      }.awaitAll()

      assertThat(codes.toSet()).containsExactly(200)
      assertThat(computer.requests.map { it.connectionIndex }.toSet()).containsExactly(0)
      assertThat(transport.asked).isEqualTo(1)
      assertThat(session.state.value).isEqualTo(LinkState.OPEN)
    }
  }

  @Test
  fun aStreamCutInTheMiddleOfADownloadEndsTheSessionAndAsksForNoOther() = runBlocking<Unit> {
    LinkStack(library).use { stack ->
      val cut = CountDownLatch(1)
      computer.on(DOWNLOAD) {
        streamed { sink ->
          sink.write(ByteArray(HALF))
          sink.flush()
          cut.await(10, TimeUnit.SECONDS)
          throw IOException("cut")
        }
      }
      val session = stack.connect(computer, transport)
      val get = LinkHttp.request(DOWNLOAD).build()

      val failure = withContext(Dispatchers.IO) {
        session.http.client(Profile.DOWNLOAD).newCall(get).await().use { response ->
          response.body.source().skip(HALF.toLong())
          computer.cut()
          cut.countDown()
          runCatching { response.body.source().readByteArray() }.exceptionOrNull()
        }
      }

      assertThat(failure).isInstanceOf(IOException::class.java)
      session.awaitState(LinkState.CLOSED)
      withTimeout(5_000) { while (stack.sessions.current.value != null) delay(10) }
      assertThat(failureOf(session, get)).isInstanceOf(SessionOverException::class.java)
      assertThat(transport.asked).isEqualTo(1)
    }
  }

  /** The other end is gone without a word, a pulled cable: the PINGs notice it within two intervals (3.3). */
  @Test
  fun aComputerThatNoLongerAnswersIsNoticedByThePings() = runBlocking<Unit> {
    LinkStack(library, LinkTimings(ping = Duration.ofMillis(200))).use { stack ->
      val session = stack.connect(computer, transport)

      transport.streams.single().goSilent()

      session.awaitState(LinkState.CLOSED)
      assertThat(transport.streams.single().isClosed).isTrue()
    }
  }

  /** An upload that fills the way holds the PINGs back too, so it has a limit of its own. */
  @Test
  fun anUploadStuckOnTheWayEndsTheSessionToo() = runBlocking<Unit> {
    LinkStack(library, LinkTimings(ping = Duration.ofMillis(200))).use { stack ->
      val session = stack.connect(computer, transport)
      transport.streams.single().getStuck()

      val upload = LinkHttp.request(UPLOAD).put(ByteArray(HALF).toRequestBody()).build()
      val failure = withTimeout(5_000) { failureOf(session, upload, Profile.UPLOAD) }

      assertThat(failure).isInstanceOf(IOException::class.java)
      session.awaitState(LinkState.CLOSED)
    }
  }

  /** The computer said GOAWAY: what is running ends well, and nothing new starts (3.5). */
  @Test
  fun aSessionTheComputerRetiresTakesNoMoreRequests() = runBlocking<Unit> {
    LinkStack(library).use { stack ->
      computer.on(DOWNLOAD) { computer.json("{}") }
      val session = stack.connect(computer, transport)
      val get = LinkHttp.request(DOWNLOAD).build()
      computer.afterAnswering = SocketEffect.ShutdownConnection

      val code = session.http.client(Profile.API).newCall(get).await().use { it.code }

      assertThat(code).isEqualTo(200)
      withTimeout(5_000) {
        while (session.state.value == LinkState.OPEN) runCatching { failureOf(session, get) }
      }
      assertThat(failureOf(session, get)).isInstanceOf(SessionOverException::class.java)
      assertThat(transport.asked).isEqualTo(1)
      session.awaitState(LinkState.CLOSED)
    }
  }

  @Test
  fun nothingButThePhonesRoutesOfThisComputerIsAskedForOnASession() = runBlocking<Unit> {
    LinkStack(library).use { stack ->
      val session = stack.connect(computer, transport)
      val elsewhere = listOf(
        "https://example.org/api/phone/jobs",
        "http://computer.invalid:443/api/phone/jobs",
        "https://computer.invalid:8443/api/phone/jobs",
        "https://computer.invalid/api/jobs",
        "https://computer.invalid/api/phone/pair/start",
      )

      elsewhere.forEach { url ->
        assertThat(failureOf(session, Request.Builder().url(url).build())).isInstanceOf(GuardedException::class.java)
      }
      assertThat(computer.requests).hasSize(1)
      assertThat(session.state.value).isEqualTo(LinkState.OPEN)
    }
  }

  @Test
  fun anAnswerIsNoLongerThanItsCap() = runBlocking<Unit> {
    LinkStack(library).use { stack ->
      computer.on(OTHER) { computer.json("x".repeat(100_000)) }
      val session = stack.connect(computer, transport)

      val failure = withContext(Dispatchers.IO) {
        runCatching {
          session.http.client(Profile.API).newCall(LinkHttp.request(OTHER).build()).await().use { it.body.string() }
        }.exceptionOrNull()
      }

      assertThat(failure).isInstanceOf(IOException::class.java)
    }
  }

  @Test
  fun theEventsEndWithTheSession() = runBlocking<Unit> {
    LinkStack(library).use { stack ->
      computer.events()
      val session = stack.connect(computer, transport)
      val end = async(Dispatchers.IO) { runCatching { stack.channel.open().collect {} }.exceptionOrNull() }
      withTimeout(5_000) { while (computer.requests.size < 2) delay(10) }

      session.close()

      assertThat(withTimeout(5_000) { end.await() }).isInstanceOf(ChannelLostException::class.java)
    }
  }

  private suspend fun failureOf(session: CarriedSession, request: Request, profile: Profile = Profile.API): Throwable? =
    runCatching { session.http.client(profile).newCall(request).await().close() }.exceptionOrNull()

  private fun streamed(write: (BufferedSink) -> Unit): MockResponse = MockResponse.Builder().body(
    object : MockResponseBody {
      override val contentLength: Long = 2L * HALF

      override fun writeTo(sink: BufferedSink) = write(sink)
    },
  ).build()

  companion object {
    private const val DOWNLOAD = "/api/phone/jobs/20261225-100000-abcd/artifacts/audio"
    private const val UPLOAD = "/api/phone/uploads/1"
    private const val OTHER = "/api/phone/reference-status"

    /** More than HTTP/2 lets through before the reader takes some of it. */
    private const val HALF = 3_000_000
    private const val DELETED = """{"type": "deleted", "id": "20261225-100000-abcd"}"""

    @JvmStatic
    @Parameterized.Parameters(name = "{0}")
    fun libraries(): List<TlsLibrary> = TlsLibrary.entries
  }
}
