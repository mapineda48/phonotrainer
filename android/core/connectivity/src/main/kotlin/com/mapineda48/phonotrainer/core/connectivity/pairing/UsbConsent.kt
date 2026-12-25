package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.mapineda48.phonotrainer.core.common.di.ApplicationScope
import com.mapineda48.phonotrainer.core.connectivity.ComputerNames
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkRecord
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkStore
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.domain.model.UsbQuestion
import com.mapineda48.phonotrainer.core.network.api.LinkSession
import com.mapineda48.phonotrainer.core.network.api.LinkSessions
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.network.api.UsableLink
import java.time.Duration
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/**
 * Whether the phone may synchronize over USB (docs/phone-link.md 5.4). The computer cannot ask for anything, so this is
 * kept by whoever makes the requests: they go through [session], which has nothing until the person agreed.
 *
 * An answer for this time only ("Not now", or "Synchronize" with "Ask every time") lasts while the computer stays
 * connected by USB: sessions follow one another without the person doing anything, so a gap of [SAME_CABLE] is still
 * the same time.
 */
@Singleton
internal class UsbConsent @Inject constructor(
  private val sessions: LinkSessions,
  private val store: LinkStore,
  @ApplicationScope scope: CoroutineScope,
) : UsableLink {
  private val thisTime = MutableStateFlow<Boolean?>(null)

  private val verdict: StateFlow<Verdict> = combine(sessions.current, store.link, thisTime, ::judge)
    .stateIn(scope, SharingStarted.Eagerly, Verdict.NoSession)

  override val session: StateFlow<LinkSession?> = verdict.map { (it as? Verdict.Usable)?.session }
    .stateIn(scope, SharingStarted.Eagerly, null)

  val question: StateFlow<UsbQuestion?> = verdict.map { (it as? Verdict.Ask)?.question }
    .stateIn(scope, SharingStarted.Eagerly, null)

  init {
    scope.launch {
      sessions.current.collectLatest { session ->
        if (session?.transport == TransportKind.USB) return@collectLatest
        if (session == null) delay(SAME_CABLE.toMillis())
        thisTime.value = null
      }
    }
  }

  suspend fun answer(synchronize: Boolean, askEveryTime: Boolean) {
    thisTime.value = synchronize
    store.setOverUsb(
      when {
        askEveryTime -> UsbAnswer.ASK_EVERY_TIME
        synchronize -> UsbAnswer.YES
        else -> UsbAnswer.NOT_YET
      },
    )
  }

  /** From Settings. Taken back while the cable is connected, it holds at once, and the question waits for the next time. */
  suspend fun set(answer: UsbAnswer) {
    if (sessions.current.value?.transport == TransportKind.USB) thisTime.value = answer == UsbAnswer.YES
    store.setOverUsb(answer)
  }

  private fun judge(session: LinkSession?, link: LinkRecord?, thisTime: Boolean?): Verdict = when {
    session == null || link == null || session.hello.computerId != link.computerId -> Verdict.NoSession
    session.transport != TransportKind.USB -> Verdict.Usable(session)
    thisTime ?: (link.overUsb == UsbAnswer.YES) -> Verdict.Usable(session)
    thisTime != null -> Verdict.NoSession
    else -> Verdict.Ask(
      UsbQuestion(ComputerNames.clean(link.name), askEveryTime = link.overUsb == UsbAnswer.ASK_EVERY_TIME),
    )
  }

  private sealed interface Verdict {
    data object NoSession : Verdict

    data class Usable(val session: LinkSession) : Verdict

    data class Ask(val question: UsbQuestion) : Verdict
  }

  companion object {
    val SAME_CABLE: Duration = Duration.ofMinutes(1)
  }
}
