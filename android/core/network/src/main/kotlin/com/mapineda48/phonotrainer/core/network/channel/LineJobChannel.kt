package com.mapineda48.phonotrainer.core.network.channel

import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.domain.model.remote.ChannelEvent
import com.mapineda48.phonotrainer.core.network.api.JobChannel
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.http.LinkHttp
import com.mapineda48.phonotrainer.core.network.http.Profile
import com.mapineda48.phonotrainer.core.network.http.await
import com.mapineda48.phonotrainer.core.network.link.DefaultLinkSessions
import com.mapineda48.phonotrainer.core.network.link.LinkParameters
import java.io.IOException
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.DelicateCoroutinesApi
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.ProducerScope
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.launch
import okhttp3.Call
import okio.BufferedSource

/**
 * The job channel over the link (docs/phone-link.md 3.4): `GET /api/phone/events` on the current session answers
 * `application/x-ndjson`, one message per line, the same messages as the WebSocket's. Lines of a type this app does not
 * know, `alive` among them, and lines that fail validation are skipped. As with the WebSocket, every end of the channel
 * is a failure ([ChannelLostException]): the computer ended it, the session did, or nothing came for 40 s, though the
 * computer sends `alive` every 15 s. Opening it again, which starts with a new snapshot, is the caller's.
 *
 * Nothing here can exhaust the memory: a line has a limit, and the next one is read when the last one was taken. What
 * the computer sends in the meantime waits on its side, held back by HTTP/2.
 */
@Singleton
internal class LineJobChannel @Inject constructor(
  private val sessions: DefaultLinkSessions,
  @IoDispatcher private val io: CoroutineDispatcher,
  private val log: PhonoLog,
) : JobChannel {
  override fun open(): Flow<ChannelEvent> = channelFlow {
    val session = sessions.current.value ?: throw ChannelLostException("There is no session with the computer.")
    val call = session.http.client(Profile.CHANNEL).newCall(LinkHttp.request(LinkParameters.EVENTS).build())
    launch {
      session.state.first { it != LinkState.OPEN }
      throw ChannelLostException("The session ended.")
    }
    launch { read(call) }
    // Whoever reads waits in the stream, where only the end of the call reaches it: this runs when the collector stops,
    // and when one of the two above fails.
    awaitClose { call.cancel() }
  }.buffer(Channel.RENDEZVOUS).flowOn(io)

  @OptIn(DelicateCoroutinesApi::class) // Only closed is asked, and what is closed stays so.
  private suspend fun ProducerScope<ChannelEvent>.read(call: Call) = try {
    call.await().use { response ->
      if (!response.isSuccessful) throw ChannelLostException("The channel was refused with HTTP ${response.code}.")
      val source = response.body.source()
      while (true) eventOf(source.nextLine())?.let { send(it) }
    }
  } catch (e: ChannelLostException) {
    throw e
  } catch (e: IOException) {
    // Nobody listens any more, and that is why the call was cancelled: it is not a failure. The channel closes, and
    // with it the call, a moment before this coroutine is cancelled.
    currentCoroutineContext().ensureActive()
    if (isClosedForSend) throw CancellationException("Nobody listens any more.")
    throw ChannelLostException("The channel was lost.", e)
  }

  /** The next line without its end; what comes after the last line end was cut short and is no message. */
  private fun BufferedSource.nextLine(): String {
    val end = indexOf('\n'.code.toByte(), 0, MAX_LINE_BYTES + 1)
    if (end < 0) {
      val why = if (buffer.size > MAX_LINE_BYTES) "sent more than a line may have" else "ended the channel"
      throw ChannelLostException("The computer $why.")
    }
    return readUtf8(end).also { skip(1) }
  }

  private fun eventOf(line: String): ChannelEvent? =
    channelEventOf(line) { why -> log.d { "channel: skipped a line ($why)" } }

  internal companion object {
    /** The longest line: a snapshot is a lean listing, and has the listing's cap (architecture 5.4). */
    const val MAX_LINE_BYTES: Long = ChannelInput.MAX_MESSAGE_BYTES
  }
}
