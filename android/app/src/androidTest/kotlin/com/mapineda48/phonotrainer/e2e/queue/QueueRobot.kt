package com.mapineda48.phonotrainer.e2e.queue

import android.Manifest
import android.app.Activity
import android.app.NotificationManager
import android.content.Context
import android.service.notification.StatusBarNotification
import android.os.SystemClock
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry
import androidx.test.runner.lifecycle.Stage
import com.mapineda48.phonotrainer.R as AppR
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.domain.model.ClipQuery
import com.mapineda48.phonotrainer.core.domain.model.ClipSummary
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.Request
import com.mapineda48.phonotrainer.core.domain.model.RequestAction
import com.mapineda48.phonotrainer.core.domain.model.RequestId
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.domain.model.UserMessage
import com.mapineda48.phonotrainer.core.domain.model.UserMessageKind
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.navigation.RequestsKey
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import com.mapineda48.phonotrainer.core.testing.computer.Reachability
import com.mapineda48.phonotrainer.core.testing.computer.RecordedCall
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.requests.RequestsRobot
import com.mapineda48.phonotrainer.e2e.share.ShareRobot
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import com.mapineda48.phonotrainer.feature.requests.R
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import com.mapineda48.phonotrainer.shell.ShellTags
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

/**
 * The queue torture suite's robot (spec 7.12, architecture 21.5, work-plan WP-19): the learner's side through the real
 * app (another app shares through the system with [share]; "Add a clip", Requests and the request detail with
 * [requests]; the Library and the feed through their own areas' robots), the computer's side through this test's
 * `FakeComputer` (its knobs, and its request log, [calls]), and the phone's own world through the global test set (the
 * scripted Wi-Fi, the clocks, the WorkManager test driver).
 *
 * Every action returns once its effect is visible; every wait has a timeout and fails with what the queue, the status
 * and the computer's log were, never a sleep. "Time passes" only when a test says so ([world]'s `time`, which moves the
 * phone's clock and the computer's together); a test that needs the next probe asks for it ([syncNow], what Home's
 * "Sync now" does) instead of waiting for the 30 s of the probe schedule.
 */
@OptIn(ExperimentalTestApi::class)
class QueueRobot(private val compose: ComposeTestRule, val phono: PhonoRobot, val world: QueueWorld) {
  private val app: Context = InstrumentationRegistry.getInstrumentation().targetContext

  val requests = RequestsRobot(compose, phono, world.queue)
  val share = ShareRobot(compose, world.queue)
  val computer: FakeComputer get() = world.computer

  private val notifications: NotificationManager = app.getSystemService(NotificationManager::class.java)

  private var log: MessageLog? = null
  private val stateLogs = ConcurrentHashMap<RequestId, ChangeLog<RequestState>>()
  private val availabilityLogs = ConcurrentHashMap<JobId, ChangeLog<ClipAvailability>>()

  /** The words of one of the app's string resources (nodes are found by resource, never by literal text). */
  fun words(id: Int, vararg args: Any): String = app.getString(id, *args)

  fun plural(id: Int, count: Int, vararg args: Any): String = app.resources.getQuantityString(id, count, *args)

  // -------------------------------------------------------------------------------------------------------------
  // The computer and the network

  /** Pairs through the real stack (`TestSeeder`) and waits for "Connected". */
  fun pair() {
    runBlocking { world.seeder.pair() }
    awaitStatus("Connected after pairing") { it is ComputerStatus.Connected }
  }

  fun status(): ComputerStatus = world.status.status.value

  fun awaitStatus(what: String, timeoutMs: Long = COMPUTER_TIMEOUT_MS, check: (ComputerStatus) -> Boolean): ComputerStatus {
    await("the status $what", timeoutMs) { check(status()) }
    return status()
  }

  /**
   * The computer stops answering (spec 7.12's "unreachable": no byte in either direction) and the phone finds out:
   * the job channel closes and, if it was not open, one probe runs, so the status claims nothing ("Checking", then
   * "Your computer isn't reachable").
   */
  fun computerOutOfReach() {
    computer.reachability = Reachability.Unreachable
    computer.dropChannel()
    if (status() is ComputerStatus.Connected) runBlocking { world.status.checkNow() }
    awaitStatus("not connected once the computer is out of reach") { it !is ComputerStatus.Connected }
  }

  /** The computer answers again, and the phone's next probe finds it ([syncNow]: the probe schedule's next turn). */
  fun computerBack() {
    computer.reachability = Reachability.Reachable
    syncNow()
  }

  /** What Home's "Sync now" does: one sync pass, which probes first unless the job channel proves the computer. */
  fun syncNow() = world.sync.syncNow(SyncReason.SYNC_NOW)

  /**
   * Runs [count] sync passes that reach the computer's listing, one after the other: the passes are serialized, so once
   * the last one has asked for the listing, every earlier one has ended (its sends, its listing's reconcile).
   */
  fun listedPasses(count: Int = 2) {
    repeat(count) { pass ->
      val mark = calls().size
      syncNow()
      await("sync pass ${pass + 1} of $count listing the library") {
        calls().drop(mark).any { it.method == "GET" && it.path == LIBRARY_PATH && it.status == OK }
      }
    }
  }

  /**
   * Runs [count] sync passes that probe the computer (`hello`), one after the other, while the status stops every pass
   * at its probe ("Connect again", "A different computer answered"): the passes are serialized, so once the last one
   * has probed, every earlier one has ended, with whatever it sent. [syncNow] only asks for a pass; this waits for it.
   */
  fun probedPasses(count: Int = 2) {
    repeat(count) { pass ->
      val mark = calls().size
      syncNow()
      await("sync pass ${pass + 1} of $count probing the computer") {
        calls().drop(mark).any { it.method == "GET" && it.path == HELLO_PATH }
      }
    }
  }

  /** Wi-Fi drops: the phone has no network ("Offline · requests wait on this phone"). */
  fun offline() {
    world.network.state.value = FakeNetworkMonitor.offline()
    awaitStatus("Offline") { it == ComputerStatus.Offline }
  }

  /** The home Wi-Fi is back: a network change, which probes the stored address (spec 7.5). */
  fun backOnWifi() {
    world.network.state.value = FakeNetworkMonitor.wifi()
  }

  /** Every request that reached the computer, in arrival order. */
  fun calls(): List<RecordedCall> = computer.requests

  // -------------------------------------------------------------------------------------------------------------
  // Requests made the learner's way

  /** Another app shares [url]; the learner adds it in the sheet, which then closes. Returns the request stored. */
  fun shareLink(url: String): RequestId {
    val before = ids()
    share.shareText(url)
    share.addToQueue()
    share.awaitClosed(SHARE_TIMEOUT_MS)
    return awaitAdded(before, 1, "the shared link $url").single()
  }

  /**
   * Another app shares [files] (name to bytes, served by its own provider) in one share; the learner adds them, the
   * phone keeps a copy of each and the sheet closes. Returns the requests, in the order shared.
   */
  fun shareVideos(files: List<Pair<String, ByteArray>>): List<RequestId> {
    val before = ids()
    files.forEach { (name, bytes) -> share.put(name, bytes) }
    share.shareFiles(files.map { (name, _) -> share.item(file = name, name = name) })
    share.addToQueue()
    share.awaitClosed(SHARE_TIMEOUT_MS)
    return awaitAdded(before, files.size, "the shared files ${files.map { it.first }}")
  }

  /**
   * In the app, from Home: "Add a clip", the link typed, "Analyze" (or "Add to queue"), then "See requests". Each time
   * starts from Home's root, so "Add a clip" is a new form (see [backHome]). [beforeSubmit] runs with the link typed,
   * just before "Analyze": a change on the computer that the link's own send must be the first to meet.
   */
  fun addLink(url: String, beforeSubmit: () -> Unit = {}): RequestId {
    val before = ids()
    backHome()
    requests.openAddClip()
    requests.type(url)
    beforeSubmit()
    requests.submit()
    phono.waitForTag(RequestsTags.ADD_DONE)
    val added = awaitAdded(before, 1, "the link $url added in the app").single()
    requests.tapScrolled(RequestsTags.ADD_SEE_REQUESTS)
    phono.assertShown(RequestsKey)
    return added
  }

  /** The [count] requests not in [before] once each waits on this phone or went further, in creation order. */
  private fun awaitAdded(before: Set<RequestId>, count: Int, what: String): List<RequestId> =
    awaitQueue("$what stored on this phone") { list ->
      list.filter { it.id !in before }.let { added -> added.size == count && added.none { it.state == RequestState.PREPARING } }
    }.filter { it.id !in before }.map { it.id }

  // -------------------------------------------------------------------------------------------------------------
  // The device queue and the library, as the real repositories report them

  fun queue(): List<Request> = runBlocking { world.queue.requests().first() }

  fun request(id: RequestId): Request = queue().single { it.id == id }

  private fun ids(): Set<RequestId> = queue().mapTo(HashSet()) { it.id }

  /** Waits until the queue satisfies [check], running [drive] at most once a second meanwhile; returns it. */
  fun awaitQueue(
    what: String,
    timeoutMs: Long = COMPUTER_TIMEOUT_MS,
    drive: (() -> Unit)? = null,
    check: (List<Request>) -> Boolean,
  ): List<Request> {
    var last = emptyList<Request>()
    await(what, timeoutMs, { "the queue was ${describe(last)}" }, drive) { queue().also { last = it }.let(check) }
    return last
  }

  /** Waits until request [id] satisfies [check]; returns it. */
  fun awaitRequest(
    id: RequestId,
    what: String,
    timeoutMs: Long = COMPUTER_TIMEOUT_MS,
    drive: (() -> Unit)? = null,
    check: (Request) -> Boolean,
  ): Request = awaitQueue(what, timeoutMs, drive) { list -> list.firstOrNull { it.id == id }?.let(check) == true }
    .single { it.id == id }

  /**
   * Starts recording the states request [id] goes through from now on, as the real repository reports them, and returns
   * once the recording has its first value; [states] returns them in order, each change once. Room may fold two quick
   * writes into one emission, so a state that lasts only between them can still be missed.
   */
  fun recordStates(id: RequestId) {
    stateLogs.remove(id)?.close()
    stateLogs[id] = ChangeLog(world.queue.request(id).map { it?.state })
  }

  /**
   * The states of [id] since [recordStates], in order, read once the recording caught up with the state the repository
   * gives now (the recording hears of a write a moment after a direct read sees it).
   */
  fun states(id: RequestId): List<RequestState> {
    val log = checkNotNull(stateLogs[id]) { "recordStates(${id.value}) first" }
    log.awaitCaughtUp("the states of ${id.value}") { queue().firstOrNull { it.id == id }?.state }
    return log.changes()
  }

  /** Starts recording the availability of clip [id] from now on, as the real repository reports it; see [availabilities]. */
  fun recordAvailability(id: JobId) {
    availabilityLogs.remove(id)?.close()
    availabilityLogs[id] = ChangeLog(world.clips.clips(ClipQuery()).map { list -> list.firstOrNull { it.id == id }?.availability })
  }

  /**
   * The availabilities of clip [id] since [recordAvailability], in order, read once the recording caught up with the
   * repository (see [states]).
   */
  fun availabilities(id: JobId): List<ClipAvailability> {
    val log = checkNotNull(availabilityLogs[id]) { "recordAvailability(${id.value}) first" }
    log.awaitCaughtUp("the availabilities of ${id.value}") { clip(id)?.availability }
    return log.changes()
  }

  /** Waits until this recording's last value is what [now] reads now; nothing to wait for when [now] reads nothing. */
  private fun <T : Any> ChangeLog<T>.awaitCaughtUp(what: String, now: () -> T?) {
    var current: T? = null
    await("$what recorded up to the repository's value", UI_TIMEOUT_MS, { "recorded ${changes()}, now $current" }) {
      current = now()
      current == null || changes().lastOrNull() == current
    }
  }

  fun clips(): List<ClipSummary> = runBlocking { world.clips.clips(ClipQuery()).first() }

  fun clip(id: JobId): ClipSummary? = clips().firstOrNull { it.id == id }

  fun onThisPhone(id: JobId): Boolean = clip(id)?.availability == ClipAvailability.OnThisPhone

  // -------------------------------------------------------------------------------------------------------------
  // What the learner sees in Requests

  /** Requests, with PhonoTrainer back in front first (after a share, the sharing app is on top). */
  fun openRequests() {
    backToApp()
    requests.openRequests()
  }

  /**
   * The learner comes back to PhonoTrainer from its launcher icon: its task comes to the front as it was (a share leaves
   * the sharing app on top). Launches the app when it is not running yet.
   */
  fun backToApp() {
    if (!phono.isLaunched()) {
      phono.launch()
      return
    }
    if (phono.isResumed()) return
    phono.deliver(checkNotNull(app.packageManager.getLaunchIntentForPackage(app.packageName)))
    await("PhonoTrainer back in front", UI_TIMEOUT_MS) { phono.isResumed() }
  }

  /**
   * PhonoTrainer in front with every tab back at its root and Home showing: what the learner reaches by pressing Back
   * until Home. A second "Add a clip" pushed over "See requests" would otherwise be the first one's key again, deeper
   * in the same stack, and share its entry (its state and ViewModel: the "Added" panel of the first link).
   */
  fun backHome() {
    backToApp()
    phono.resetStacks()
    phono.assertShown(HomeKey)
  }

  /** Waits until [id]'s card in Requests shows [words] (its state line, a reason, or its failure title). */
  fun awaitCard(id: RequestId, words: String) {
    val card = hasTestTag(RequestsTags.request(id))
    val text = hasWords(words)
    await("\"$words\" on the card of ${id.value}", UI_TIMEOUT_MS, { "the card read ${texts(card)}" }) {
      runCatching { compose.onNodeWithTag(RequestsTags.LIST).performScrollToNode(card) }.isSuccess &&
        compose.onAllNodes((text and card) or (text and hasAnyAncestor(card))).fetchSemanticsNodes().isNotEmpty()
    }
  }

  /** Waits until Requests shows its list, and no card of [id] in it. */
  fun awaitNoCard(id: RequestId) {
    await("no card of ${id.value} in Requests", UI_TIMEOUT_MS) {
      compose.onAllNodes(hasTestTag(RequestsTags.LIST)).fetchSemanticsNodes().isNotEmpty() &&
        compose.onAllNodes(hasTestTag(RequestsTags.request(id))).fetchSemanticsNodes().isEmpty() &&
        runCatching { compose.onNodeWithTag(RequestsTags.LIST).performScrollToNode(hasTestTag(RequestsTags.request(id))) }.isFailure
    }
  }

  /** Waits until the connection line at the top of Requests reads [words]. */
  fun awaitLine(words: String) = awaitInRequests(RequestsTags.LINE, words)

  /**
   * Waits until Requests shows the head of group [kind] ("ATTENTION", "WAITING") reading [words], in any case: the head
   * is a kicker, drawn in capitals.
   */
  fun awaitGroup(kind: String, words: String) = awaitInRequests(RequestsTags.group(kind), words, ignoreCase = true)

  /** Waits until the queue's pause notice shows, with its action reading [action] ("Connect again", "Details"). */
  fun awaitPaused(action: String) {
    awaitInRequests(RequestsTags.PAUSED, words(R.string.requests_paused))
    awaitInRequests(RequestsTags.PAUSED_ACTION, action)
  }

  private fun awaitInRequests(tag: String, words: String, ignoreCase: Boolean = false) {
    val node = hasTestTag(tag)
    val text = hasWords(words, ignoreCase)
    await("\"$words\" in $tag", UI_TIMEOUT_MS, { "it read ${texts(node)}" }) {
      runCatching { compose.onNodeWithTag(RequestsTags.LIST).performScrollToNode(node) }.isSuccess &&
        compose.onAllNodes((text and node) or (text and hasAnyAncestor(node))).fetchSemanticsNodes().isNotEmpty()
    }
  }

  /** Taps [action] on [id]'s card in Requests. */
  fun tapOnCard(id: RequestId, action: RequestAction) = requests.tapOnCard(id, action)

  /** "Stop analyzing" in the cancel confirmation. */
  fun confirmCancel() = confirmIn(RequestsTags.CANCEL_DIALOG, R.string.requests_cancel_confirm)

  /** "Remove" in the remove confirmation. */
  fun confirmRemove() = confirmIn(RequestsTags.REMOVE_DIALOG, R.string.requests_remove_confirm)

  /** Waits for the dialog tagged [dialog] to say [body] (a string resource). */
  fun awaitDialog(dialog: String, body: Int) {
    requests.await(hasText(words(body), substring = true) and hasAnyAncestor(hasTestTag(dialog)))
  }

  private fun confirmIn(dialog: String, label: Int) {
    val button = hasText(words(label)) and hasClickAction() and hasAnyAncestor(hasTestTag(dialog))
    requests.await(button)
    compose.onNode(button).performClick()
    compose.waitForIdle()
  }

  // -------------------------------------------------------------------------------------------------------------
  // What the learner sees in the Library

  /** Whether the Library row of clip [id] shows [words] (its availability, its origin). */
  fun rowSays(id: JobId, words: String): Boolean {
    val row = hasTestTag(LibraryTags.row(id))
    val text = hasWords(words)
    return compose.onAllNodes((text and row) or (text and hasAnyAncestor(row))).fetchSemanticsNodes().isNotEmpty()
  }

  /** Waits until the Library row of clip [id] shows [words]. */
  fun awaitRow(id: JobId, words: String) =
    await("\"$words\" on the Library row of ${id.value}", UI_TIMEOUT_MS, { "it read ${texts(hasTestTag(LibraryTags.row(id)))}" }) {
      rowSays(id, words)
    }

  // -------------------------------------------------------------------------------------------------------------
  // One-shot notices

  /**
   * Starts recording every one-shot message the app posts from now on (the shell shows each as a snackbar), and returns
   * once the recording listens.
   */
  fun recordMessages() {
    log?.close()
    log = MessageLog(world)
  }

  /**
   * How many messages of [kind] reached the shell since [recordMessages]. The shell shows one message at a time and
   * keeps the others waiting behind it (each snackbar stays 10 s), so count after [dismissNotices].
   */
  fun messages(kind: UserMessageKind): Int = checkNotNull(log) { "recordMessages() first" }.count(kind)

  /** Waits for the snackbar to show [words]. */
  fun awaitNotice(words: String) {
    val notice = hasText(words) and (hasTestTag(ShellTags.SNACKBAR) or hasAnyAncestor(hasTestTag(ShellTags.SNACKBAR)))
    await("the notice \"$words\"", UI_TIMEOUT_MS) { compose.onAllNodes(notice).fetchSemanticsNodes().isNotEmpty() }
  }

  /**
   * The learner taps "Dismiss" on every notice the shell has, one after the other: the one shown and the ones waiting
   * behind it, each noted in the message log as it shows. Returns once no message is left, so a count taken then
   * includes every message posted before this call. Needs PhonoTrainer in front (the shell draws the snackbar).
   */
  fun dismissNotices() {
    val dismiss = hasText(words(AppR.string.message_dismiss)) and hasClickAction() and
      hasAnyAncestor(hasTestTag(ShellTags.SNACKBAR))
    var shown: UserMessage? = null
    await("every notice dismissed", UI_TIMEOUT_MS, { "the last notice shown was ${shown?.kind}" }) {
      val current = world.messages.current.value
      if (current != null) {
        shown = current
        log?.note(current)
        // A tap on a snackbar still drawn for a message already gone changes nothing; the next poll taps again.
        if (compose.onAllNodes(dismiss).fetchSemanticsNodes().isNotEmpty()) {
          runCatching { compose.onAllNodes(dismiss).onFirst().performClick() }
        }
      }
      current == null
    }
  }

  // -------------------------------------------------------------------------------------------------------------
  // Notifications

  /** Notifications are allowed (Android 13's permission granted), and none of an earlier test is listed. */
  fun allowNotifications() {
    InstrumentationRegistry.getInstrumentation().uiAutomation
      .grantRuntimePermission(app.packageName, Manifest.permission.POST_NOTIFICATIONS)
    notifications.cancelAll()
    await("no notification of an earlier test", UI_TIMEOUT_MS) { notifications.activeNotifications.isEmpty() }
  }

  /** The app's notifications listed now whose tag starts with [prefix] (`AndroidNotifier.TAG_CLIP`, `TAG_REQUEST`). */
  fun notificationsTagged(prefix: String): List<StatusBarNotification> =
    notifications.activeNotifications.filter { it.tag?.startsWith(prefix) == true }

  // -------------------------------------------------------------------------------------------------------------
  // Waiting

  /**
   * Waits until [check] holds, at most [timeoutMs]; [drive], when given, runs at most once a second meanwhile (a sync
   * pass, released work). The failure says what [state] was, and the status and the computer's last requests.
   */
  fun await(
    what: String,
    timeoutMs: Long = COMPUTER_TIMEOUT_MS,
    state: () -> String = { "" },
    drive: (() -> Unit)? = null,
    check: () -> Boolean,
  ) {
    var drivenAt = 0L
    try {
      compose.waitUntil(timeoutMs) {
        if (drive != null) {
          val now = SystemClock.uptimeMillis()
          if (now - drivenAt >= DRIVE_EVERY_MS) {
            drivenAt = now
            drive()
          }
        }
        check()
      }
    } catch (timeout: ComposeTimeoutException) {
      val calls = calls().takeLast(LOGGED_CALLS).joinToString { "${it.method} ${it.path} ${it.status}" }
      throw AssertionError("$what did not happen within $timeoutMs ms; ${state()}; status ${status()}; last calls: $calls", timeout)
    }
  }

  /**
   * [words] as the learner and TalkBack get them: in a text, or in the content description of a node that speaks for
   * its children (Requests' connection line and the Library's rows read as one sentence).
   */
  private fun hasWords(words: String, ignoreCase: Boolean = false): SemanticsMatcher =
    hasText(words, substring = true, ignoreCase = ignoreCase) or
      hasContentDescription(words, substring = true, ignoreCase = ignoreCase)

  private fun texts(matcher: SemanticsMatcher): String = runCatching {
    compose.onAllNodes(matcher or hasAnyAncestor(matcher)).fetchSemanticsNodes()
      .flatMap { node ->
        node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } +
          node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()
      }
      .joinToString(" | ")
  }.getOrDefault("(nothing on screen)")

  private fun describe(list: List<Request>): String =
    list.joinToString(prefix = "[", postfix = "]") { "${it.kind} ${it.state} job=${it.jobId?.value} error=${it.lastError?.code}" }

  /** Ends what the test left: messages, notifications, sheets, the sharing app, and every activity of the app. */
  fun finish() {
    log?.close()
    (stateLogs.values + availabilityLogs.values).forEach(ChangeLog<*>::close)
    stateLogs.clear()
    availabilityLogs.clear()
    notifications.cancelAll()
    share.finishSheets()
    share.finishSharingApp()
    InstrumentationRegistry.getInstrumentation().runOnMainSync {
      val monitor = ActivityLifecycleMonitorRegistry.getInstance()
      LIVE_STAGES.flatMap { monitor.getActivitiesInStage(it) }.filterNot(Activity::isFinishing).forEach(Activity::finish)
    }
  }

  /**
   * The messages of one test, each id once: those [UserMessages.current] shows from the moment the log exists (it waits
   * for the flow's first value), and those [dismissNotices] notes as it dismisses them.
   */
  private class MessageLog(world: QueueWorld) : AutoCloseable {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val seen = ConcurrentHashMap<Long, UserMessageKind>()

    init {
      val listening = CompletableDeferred<Unit>()
      scope.launch {
        world.messages.current.collect { message ->
          message?.let(::note)
          listening.complete(Unit)
        }
      }
      awaitListening(listening)
    }

    fun note(message: UserMessage) {
      seen[message.id] = message.kind
    }

    fun count(kind: UserMessageKind): Int = seen.values.count { it == kind }

    override fun close() = scope.cancel()
  }

  /**
   * The values [source] takes, each change once, in order; nulls (nothing to report yet, or gone) are skipped. The
   * constructor returns once [source] gave its first value (a Room flow observes its tables before it queries them).
   */
  private class ChangeLog<T : Any>(source: Flow<T?>) : AutoCloseable {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val seen = CopyOnWriteArrayList<T>()

    init {
      val listening = CompletableDeferred<Unit>()
      scope.launch {
        source.collect { value ->
          if (value != null && seen.lastOrNull() != value) seen += value
          listening.complete(Unit)
        }
      }
      awaitListening(listening)
    }

    fun changes(): List<T> = seen.toList()

    override fun close() = scope.cancel()
  }

  companion object {
    /** A wait that involves the computer: probes of an unreachable one take 3 s each (spec 7.5). */
    const val COMPUTER_TIMEOUT_MS = 45_000L
    const val UI_TIMEOUT_MS = 15_000L
    const val SHARE_TIMEOUT_MS = 30_000L
    const val DRIVE_EVERY_MS = 1_000L
    private const val LOGGED_CALLS = 30
    private const val LISTENING_TIMEOUT_MS = 10_000L

    /** Waits until a recording's flow gave its first value, so nothing that happens after it starts is missed. */
    private fun awaitListening(listening: CompletableDeferred<Unit>) =
      runBlocking { withTimeout(LISTENING_TIMEOUT_MS) { listening.await() } }

    private val LIVE_STAGES = listOf(
      Stage.PRE_ON_CREATE, Stage.CREATED, Stage.STARTED, Stage.RESUMED, Stage.PAUSED, Stage.STOPPED, Stage.RESTARTED,
    )

    const val HELLO_PATH = "/api/phone/hello"
    const val LIBRARY_PATH = "/api/phone/library"
    const val LINKS_PATH = "/api/phone/jobs/link"
    private const val OK = 200
    const val UPLOADS_PATH = "/api/phone/uploads"

    fun cancelPath(job: JobId) = "/api/phone/jobs/${job.value}/cancel"

    fun rerunPath(job: JobId) = "/api/phone/jobs/${job.value}/rerun"

    fun uploadPath(key: RequestId) = "$UPLOADS_PATH/${key.value}"

    fun artifactPath(job: JobId, name: String) = "/api/phone/jobs/${job.value}/artifacts/$name"

    /** [size] bytes that differ for each [salt]: a file the sharing app holds (the queue never reads inside it). */
    fun bytes(size: Int, salt: Int): ByteArray = ByteArray(size) { i -> (i * PRIME + salt * SALT_STEP + (i ushr 8)).toByte() }

    private const val PRIME = 31
    private const val SALT_STEP = 97
  }
}
