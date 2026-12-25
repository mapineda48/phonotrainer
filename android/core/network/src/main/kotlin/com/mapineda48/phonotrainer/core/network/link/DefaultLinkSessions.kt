package com.mapineda48.phonotrainer.core.network.link

import com.mapineda48.phonotrainer.core.common.di.ApplicationScope
import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkOffer
import com.mapineda48.phonotrainer.core.network.api.LinkSessions
import com.mapineda48.phonotrainer.core.network.api.LinkState
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.LinkedComputer
import java.util.concurrent.atomic.AtomicInteger
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * The one-session rule on the phone (docs/phone-link.md 3.5). The computer applies the same rule by itself, so both
 * sides reach the same decision without talking about it; when they do not, because one of them noticed a dead link
 * first, the session that one closes ends here too.
 */
@Singleton
internal class DefaultLinkSessions @Inject constructor(
  private val opener: LinkOpener,
  private val timings: LinkTimings,
  @ApplicationScope private val scope: CoroutineScope,
  @IoDispatcher private val io: CoroutineDispatcher,
  private val log: PhonoLog,
) : LinkSessions {
  private val currentSession = MutableStateFlow<CarriedSession?>(null)
  private val deciding = Mutex()

  /** How many times everything was closed: a session that was being opened then belongs to the past. */
  private val closings = AtomicInteger()

  override val current: StateFlow<CarriedSession?> = currentSession.asStateFlow()

  override suspend fun connect(transport: LinkTransport, computer: LinkedComputer): LinkOffer {
    val closingsBefore = closings.get()
    return when (val attempt = opener.open(transport, computer)) {
      is LinkAttempt.Failed -> LinkOffer.Failed(attempt.reason)
      is LinkAttempt.Opened -> decide(attempt.session, closingsBefore)
    }
  }

  private suspend fun decide(session: CarriedSession, closingsBefore: Int): LinkOffer {
    var kept = false
    try {
      return deciding.withLock {
        val old = currentSession.value
        if (old != null && isBetter(old, session) && old.answers()) {
          LinkOffer.Unneeded
        } else {
          put(session, old)
          // Looked at after it is the current one: close() counts first, so one of the two sees the other.
          kept = closings.get() == closingsBefore
          if (kept) LinkOffer.Current(session) else LinkOffer.Failed(LinkFailure.HUNG_UP)
        }
      }
    } finally {
      if (!kept) session.close()
    }
  }

  /** Whether [old] is worth more than [new]. Two computers do not compare: the one that came last is the paired one. */
  private fun isBetter(old: CarriedSession, new: CarriedSession): Boolean =
    old.hello.computerId == new.hello.computerId && old.transport.isBetterThan(new.transport)

  private fun put(session: CarriedSession, old: CarriedSession?) {
    currentSession.value = session
    log.i { "link: session over ${session.transport}${old?.let { ", instead of ${it.transport}" }.orEmpty()}" }
    scope.launch(io) {
      session.state.first { it != LinkState.OPEN }
      currentSession.compareAndSet(session, null)
      session.finish()
      log.i { "link: the session over ${session.transport} ended" }
    }
    if (old == null) return
    // Over the same transport the old one is almost certainly dead, and a worse one has just failed to answer.
    val mayFinish = session.transport.isBetterThan(old.transport) && old.hello.computerId == session.hello.computerId
    if (mayFinish) old.retire() else old.close()
  }

  @OptIn(ExperimentalCoroutinesApi::class)
  override suspend fun awaitRemoteTurn() {
    currentSession.mapLatest { session ->
      if (session == null) delay(timings.beforeRemote.toMillis())
      session
    }.first { it == null }
  }

  override fun close() {
    closings.incrementAndGet()
    currentSession.value?.close()
  }
}
