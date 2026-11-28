# PhonoTrainer for Android: integration decisions

Decisions the integrator (WP-19, then WP-26) takes where the planning documents leave a choice open, and the
measurements the work plan asks to record (NFR-02 with and without the Baseline Profile, NFR-03, the 16 KB alignment).
Newest first within each section. The planning documents stay authoritative; an entry here never changes behaviour
they fix.

## App shell

### I-30 A card takes the height its content lays out; a sheet's drag handle is a labelled 48 dp control (2026-11-27, WP-03; CR-A11Y-1, CR-A11Y-3)

CR-A11Y-3: `PaperCard` fixed its height at its content's minimum intrinsic height (`height(IntrinsicSize.Min)`) so the
alert variant's bar could fill it. Compose's `FlowRow` answers that height by breaking its lines on its items' minimum
intrinsic widths (a chip counts as wide as its longest word), so it claims fewer lines than it lays out. Measured with
Robolectric native graphics at font scale 2.0: the chip "Vowel reduction · 41" is 150 dp at its minimum and 270 dp at
its maximum intrinsic width, and the first group of Home's "Watch by change" at 380 dp asks for 172 dp and lays out
232 dp. The card ended before its last groups, and the `FlowRow` placed none of the lines that no longer fit. On the
managed device, on the first run, "Linking", "H-dropping", "Lexical contraction" and "Elided word" were laid out at
0 × 0 dp.

The card is now a `Column` as tall as its content measures, and the alert bar is drawn along it at the start
(`drawBehind`, RTL-aware) with a 4 dp start padding. The `CardsPreview` and `ControlsPreview` goldens are unchanged. A
plain `FlowRow` is now safe in a card, and `IntrinsicFlowRow` keeps working. `Notice` keeps the same pattern for its
caution bar, so a `FlowRow` in a notice's action is still unsafe. `CardLayoutTest` (`:core:designsystem`) and
`HomeChangesLayoutTest` (`:feature:home`) fail without the change.

CR-A11Y-1: Material 3 1.4.0 makes a modal sheet's drag handle a control (a click that expands or dismisses the sheet,
plus Dismiss, Expand and Collapse). `PhonoSheet` filled it with the wordless `SheetHandle` (32 × 24 dp). `PhonoSheet`'s
handle now sits in a 48 × 48 dp box with Material's own label, "Drag handle" (`ui_sheet_handle`), which Material merges
into its control. Material's default handle is also 48 dp tall (22 dp around a 4 dp bar), so sheet content starts 24 dp
lower. `SheetHandle` stays decorative for the share sheet. `PhonoSheetA11yTest` (`:core:ui`) fails without the change.

Device proof with both `KnownDefects` entries removed (I-26): `SeededSweepTest` 11/11, `UnpairedSweepTest` 29/30, and
the Home keyboard walk passes. `UnpairedSweepTest.settings` failed before its Mix sheet with or without these changes:
the walk had already closed the "At the end of a short" menu, and the sweep's Back then left Settings; the sweep now
presses Back only while the menu shows. Without the fixes, `UnpairedSweepTest.ipaChart` and `.home` fail on exactly
these defects.

### I-29 Home's blocks keep their last answer across absences (2026-11-27, WP-15)

`HomeViewModel.state` stops its upstream 5 s after Home leaves the screen. Its block sources began each subscription
with an `onStart` placeholder. After a longer absence, the first state of the new subscription, drawn before Room
answered, therefore showed Home without Keep watching or "New on this phone", with empty chips and practice card, and
with shelf cards lacking their details. The result was a flicker, a page height changing under the scroll anchor, and
blocks TalkBack lost and found again.

Each source is now a `StateFlow` of its own (`kept(initial)`, `WhileSubscribed(5 s)`). The placeholder is only its first
value ever; on return the last answer shows until the repository answers again. The Keep watching card and the shelf
wait for their shorts and details instead of drawing a partial card first.

Proof: `HomeViewModelTest.comingBackAfterALongAbsenceKeepsEveryBlockWhileTheRepositoriesAnswerAgain`, with repositories
that answer 20 ms after each subscription as Room does, fails before the change and passes after it.

### I-28 The feed holds its clip only while Watch is visible (2026-11-27, WP-17; QT-10)

`WatchViewModel` held its `ClipLease` on the clip on screen for its whole life, and the Watch tab keeps a started feed
(architecture 16.2). So a clip deleted on the computer while the learner was on another tab stayed on the phone, without
its notice, until another feed replaced this one (I-24).

The lease now follows `setVisible`, the signal that already releases the player pool (architecture 11.2). It is released
when Watch stops being visible (another tab, Back to Home, a destination pushed over Watch, the app in the background)
and taken again on return. A lesson sheet over the feed keeps Watch visible, so the feed keeps its lease.

A configuration change is not a leave (spec 5.2: rotation and split screen lose no content). `WatchRoute` passes
`Activity.isChangingConfigurations` with each stop and disposal (`observeVisibility`): the pool still stops its
decoders, but the feed keeps its lease through the recreation. A real leave afterwards releases it, even with no start
in between.

A feed that comes back to a clip removed meanwhile drops that clip's shorts at once, as at a swipe (spec F-06 States),
and enters the page now in their place. It does not report the removed short's visit, so no progress returns for a clip
that left the phone. It does the same when the removal had already begun as the learner came back and the clip goes just
after the lease was taken again. A clip the feed held all along still leaves at the next swipe.

Proof: `WatchViewModelTest` (lease on leave and return, through a configuration change, gone on return, gone just after
return), `WatchNavigationTest.aStopAndADisposalSayWhetherTheActivityIsOnlyRecreated`, `e2e/watch/WatchDeletionTest` (a
recreation keeps a deleted clip until the learner leaves; it fails without the configuration-change handling), and
`e2e/queue/Qt10DeletedWhileOpenTest`, which fails before the change and passes after it on the managed device.

### I-22 The per-tab state proof runs on the real sync stack and tells ViewModels apart by their first state (2026-11-02, WP-19)

I-19 left `e2e/library/LibraryStateTest` uninstalling `SyncModule` and binding settable fakes until the sync engine
(WP-08) was merged, which it was on 2026-10-18. The class now keeps every production binding. `LibraryCatalogue.seed`
puts its fifty clips on the test's fake computer a minute apart (`TestTime`, so "Newest first" follows their
numbers), `TestSeeder.bringToPhone` pairs and runs a sync pass (I-23), and the five clips the catalogue keeps off the
phone are removed with `ClipRepository.removeFromPhone`, the learner's own action.

The ViewModel was told apart by `CountingClipRepository`, a decorator that counted the Library's subscriptions to the
catalogue; a decorator of the real repository can only be bound by uninstalling `SyncModule`. The count gives way to
the Library's first state: `LibraryViewModel.state` starts with `Catalogue.Loading`, which only a new ViewModel shows
(and "Try again"), while a kept ViewModel keeps its last list when its subscription starts again (its KDoc,
F-04-AC5). That state lasts until Room's first answer, a frame or two, so the Compose test API, which looks only once
the app is idle, never sees it. `e2e/support/DrawnTagWatch` adds an `OnDrawListener` to every activity from
`onActivityPostCreated`, before the activity's first frame (so a recreated activity is watched from its start), and
reads each drawn frame's semantics tree for `LibraryTags.LOADING`. The tab-switch test and the foreground half of the
recreate test assert that it was never drawn; the restore test asserts that it was (a new ViewModel, so what the
Library kept came from the saved state alone), which is also the watch's positive control. Unlike the count, it does
not depend on each tab switch ending within the ViewModel's 5 s `WhileSubscribed` window.

The H1 mutation scripts of I-19 were lost with the orchestration scratchpad, so the check moved with the class is
written down here. Two mutants of `PhonoShell`, each re-applied by hand before a run:
- A, one decorated list: `rememberDecoratedNavEntries` called once, on `stack(HOME) + stack(current)` (with the same
  two decorators and the same entry wrapper), in place of the per-stack map;
- B, only the shown stacks decorated: `listOf(Tab.HOME, current).distinct()` in place of `Tab.entries` when the map of
  decorated stacks is built, so an inactive tab's decoration leaves the composition.
On 2026-11-02, under each mutant, `aTabSwitchKeepsTheViewModelAndItsState`, `aRecreateKeepsTheViewModelAndItsState`
and `aRestoreFromSavedStateAloneKeepsTheState` failed (the scrolled row was gone when the Library came back) and the
class's four other tests passed; without a mutant all seven pass. Any rewrite of the shell's stack decoration re-runs
both.

The removal test's "sends nothing to the computer" (F-05-AC11) now reads "asks the computer to change nothing": every
request after the first tap is a `GET`, since a paired phone keeps reading its computer (health, listing, channel).

### I-19 The per-tab state proof runs on the real Library (2026-10-17, WP-19; CR-WP16-1)

Architecture 16.2's per-tab state (Android review H1, WP-02's Proof) was proved by `e2e/smoke/PerTabStateTest` on the
M2 Library stub, which drew an instance marker and numbered placeholder rows for it. WP-16's real Library draws
neither, so that test failed at run time once WP-16 was merged (3/3: the stub's search field and rows are gone). Its
three scenarios (tab switches, a recreate with the Library's tab in the background and in the foreground, a restore
from the saved state alone) now run on the real Library in WP-16's `e2e/library/LibraryStateTest`, opened on the Learn
tab's stack, with the ViewModel told apart by the catalogue's subscription count. `PerTabStateTest` is deleted rather
than reduced to "the Library opens on a tab stack": `NavigationSmokeTest` already opens every destination, so a reduced
copy would prove nothing new. The stub-only `LibraryTags.INSTANCE` and `row(Int)` went with it.

Any rewrite of `PhonoShell`'s stack decoration re-runs the two H1 mutation scripts (the orchestration scratchpad's
`impl/WP-02/h1-mutation/`, kept outside the repository) against
`com.mapineda48.phonotrainer.e2e.library.LibraryStateTest`: under each mutant its three per-tab tests must fail, and
they did on WP-16's branch before its merge (WP-16's hand-off). Until the sync engine (WP-08) is merged that class
uninstalls `SyncModule` and binds settable fakes (work-plan 2.4); when WP-08 lands it moves to `TestSeeder.seedLibrary`,
and the H1 check moves with it (done in I-22, which also records the two mutants).

### I-12 The shell draws WP-03's frame and leaves the top inset to each destination (2026-10-11, WP-19)

The wave-1 review (architecture finding 1, completeness WP-03 item 4; WP-03's CR-3) found the shell on Material's
`Scaffold`, `NavigationBar` and `SnackbarHost`, and `Scaffold`'s content padding put every destination below the status
bar, against architecture 16.5 ("every screen … consume system-bar insets themselves") and design 10 (status bar edge
to edge, the feed one card per screen height minus the bottom bar). `PhonoShell` now composes a stateless
`ShellFrame`: the `page` colour with `paperGrain()`, the "Connect again" banner as a caution `Notice` with its action,
the destinations, one `PhonoSnackbar` for `UserMessages.current` (10 s unless TalkBack is on, then it waits; "Dismiss"
reports it done), the announcer's live region and `PhonoBottomBar` on the bottom edge.

The inset contract, which every wave-2 destination follows:
- the shell never pads a destination with the status-bar inset: a destination applies `statusBarsPadding()` (or draws
  its top bar or title behind the status bar with that padding), and the feed is full bleed;
- the bottom bar's sheet continues behind the navigation bar (the gesture area) and its items keep clear of the system
  bars and cutouts (`safeDrawing`, horizontal and bottom); the destinations see the bar's measured height, navigation
  bar included, as consumed at the bottom (`consumeWindowInsets`), so their `navigationBarsPadding()` is zero and
  their `imePadding()` counts from the top of the bar, as `Scaffold` content does;
- while the banner shows, it pads the status bar itself and its height is consumed at the top the same way;
- horizontal insets are each destination's (landscape navigation bar, cutouts), except the bar's and the snackbar's.

Two of CR-3's names have no use in the shell: `PhonoTopBar` belongs to the secondary destinations (design 9.24) and
`PhonoDialog` to the feature that asks (design 9.23); the shell draws neither a top bar nor a dialog in v1-core (the
CR-01-A2 messages are snackbars). `PhonoSnackbar` has no modifier for its action, so the "Dismiss" button has no test
tag of its own; tests find it by its string. The bar is not hidden under a full-height sheet: the lesson and phrase
sheets are `ModalBottomSheet` windows, which cover it.

Proof: `e2e/smoke/ShellFrameTest` on the managed device. Its image (aosp-atd) draws no status bar, so the test hands
the window content the insets of a phone with a 32 dp status bar and a 24 dp navigation bar; on the old shell Home's
top was 32 dp (red), on the new one every destination starts at 0 and the bar sits on the bottom edge with its items
above the navigation bar. `ShellFrameScreenTest` (Robolectric, on the harness of I-13) checks the frame at font scale
2.0 light and dark and the colour-vision palette with the accessibility audit, and the snackbar's 10 s and TalkBack
behaviour. `NavigationSmokeTest`, `PerTabStateTest` and `NotificationTapTest` are unchanged and green. Until the
features replace their stubs, `DestinationStub` (WP-03's) starts under the status bar; WP-03 or the features add
`statusBarsPadding()`.

## Data and the frozen contract

### I-34 "Last synced" compares server ids once the sync engine names the listing's computer (2026-11-27, WP-07 follow-up; pending)

`PairedComputer.lastSync` (F-21, F-22) counts the sync engine's last complete listing (`SyncController.lastSynced`,
CR-WP08-1) only when it is not older than the pairing. So a pass still running for a computer the learner forgot can end
after the next pairing and read as the new computer's "Last synced", and "Connect again" with the same computer hides
its valid time until the next listing. `sync_meta` records the computer each listing came from (`listing_server_id`,
written with the time), but `SyncController` gives only the time.

The rule is in place in `:core:connectivity` (`DefaultComputerStatusRepository`), which reads listings as
`LastListing(serverId, at)`: a listing that names its computer counts when it is the paired computer's, however old, and
never when it is another computer's, however recent; one that names none counts only from the pairing on, as before.
`LastSyncTest` covers both rules; its server-id test fails with the time rule alone.

Pending: the server ids arrive only once the sync engine names the listing's computer. Until then the one source,
`SyncController.listings()`, maps `lastSynced` with no server id, so nothing changes yet. The change requests that bring
them are FOLLOWUP-CONN-TOOLING's 3 to 6: `SyncedListing` and `SyncController.lastListing` in `:core:domain` (frozen
contract, additive), `SyncMeta.observeLastListing` with one write of the listing's keys (`:core:sync`, `SyncMetaDao`,
WP-08), the fake's `lastListingFlow` (`:core:testing-jvm`), and `listings()` read from `lastListing` (WP-07).
Architecture 3.4's note on `PairedComputer.lastSync` changes with them. Open with them: whether the listing's library
id, which `sync_meta` also keeps, should be compared too, so that a computer whose library was replaced does not show
the old library's time.

### I-31 A clip deleted on the computer offers nothing that leads to the feed, on its rows too (2026-11-27, WP-16; CR-FOLLOWUP-LIB-1, CR-A11Y-2)

`ClipSummary.deletedOnComputer` (CR-FOLLOWUP-LIB-1, `:core:domain`, additive), which `ClipMapping.summary` fills
(CR-FOLLOWUP-LIB-2, WP-08), lets the Library row's menu offer only "Open clip page" for a clip the computer deleted
while another screen holds it. `ClipRow` and `ClipCard` drop their "Watch" TalkBack action for it, and the Clip page's
Transcript slot gets a phrase opener that does nothing, like the page's other feed openers. Home's shelf card loses that
TalkBack action with `ClipCard`, but its menu still offers "Watch": hiding it is WP-15's change request
CR-FOLLOWUP-LIB-4, pending. The corpus never indexes such a clip (`ClipDao.needingIndex`), so one rule,
`ClipRules.nothingStored`, decides both the "On this phone" block's "Nothing of this clip is on this phone." and the
Shorts tab's note. Otherwise the tab says "This clip's shorts aren't on this phone.". Product-spec F-05 States records
the behaviour.

CR-A11Y-2: `ClipCard` and `ClipRow`'s open target, the Clip page's tabs, its Shorts rows and its change rows draw
`Modifier.focusRing`. Proof: one Robolectric test per control (each fails without its ring), and on 2026-11-27
wp/WP-19-a11y's `KeyboardTraversalTest`, with `KnownDefects.drawsNoFocusRing` returning false, passed 4/4 on
`pixel9Api36` (Home, Clip page, Settings, Shift+Tab and D-pad). That exemption has since been removed (I-26).

`LibraryDeletionTest` waits as `TestSeeder` does (I-23): it never releases the periodic sync, and it asks for the next
sync pass only after the computer has answered the last pass's listing. It asserts that the wait said hello fewer than
20 times.

### I-27 A request keeps its job's last separation note (2026-11-27, WP-09; CR-WP22-3)

The request detail shows "Separate the dialogue" skipped when the computer skipped it (server-contract 6.3 `separation`;
design 9.19). A job's live facts are kept in memory only (`QueueLive`). Without them, a request reads its job from the
catalogue mirror, whose `has_dialogue` is the separation a finished analysis applied. So a job still running whose
separation was skipped read as separated after a restart, and offline in "Last known".

Decision: `request.job_separation` (TEXT, nullable, a `SeparationNote` name), folded into schema 1 while no build is
installed (architecture 4.2 and 4.4). The state machine writes it on every report of the job (listing, job channel, an
answer) and clears it when a re-run moves the request to a new job. `ClipFacts.separation` reads it only without live
facts, after the learner's own "off" and after a finished job's analysis, which stays authoritative. Rejected: a
`clip.separation` column (also correct, keyed by job, but it changes `ClipEntity`, WP-08's row mapping and WP-09's view
for a fact only own requests show), and reusing `state_reason` (it means the phone-side copy code).

Applied in two steps: the column on `RequestEntity` (`:core:database`, schema 1's JSON regenerated), then WP-09's half
(`RequestMachine`, `QueueSender`, `ClipFacts`). Proof:
`QueueFlowsTest.aSeparationTheComputerSkippedOrTheLearnerTurnedOffNeverReadsAsDone` (a restart while running) and
`RequestMachineTest.theJobsSeparationNoteIsKeptWithTheRequestUntilARerunReplacesTheJob` fail without WP-09's half;
`ClipFactsTest.withoutTheJobARunningJobsSkipIsTheNoteItLastReported` covers the order in which the note is read.

### I-17 Schema 1 states its NOT NULL columns and defaults (2026-10-11, WP-19)

Wave-1 review, architecture finding 3: WP-02 made a column NOT NULL only where architecture 4.2 says so, so
`saved_item`'s `UNIQUE(kind, job_id, segment, word)` let a short be saved twice (SQLite treats NULLs in a UNIQUE key as
distinct) and every counter started NULL, so `x = x + 1` stayed NULL. Folded into version 1 (architecture 4.4: no
build is installed before WP-25), by one rule for both databases:
- kinds, states and the times a row is written with are NOT NULL: `request.kind`, `state`, `created_at`, `updated_at`;
  `request_op.kind`, `state`, `created_at`; `artifact.role`, `remote_status`, `local_state`, `updated_at`;
  `clip.first_seen_at`; `saved_item.kind`, `job_id`, `segment`, `saved_at`; `short_seen.first_seen_at`,
  `last_seen_at`; `feed_position.mode_json`, `updated_at`; `change_met.first_met_at`; `study_set.kind`, `local_date`,
  `seed`, `rule_version`, `created_at`; `study_set_item.kind`; `practice_session.seed`, `questions_json`,
  `created_at`;
- counters and 0/1 flags are NOT NULL DEFAULT 0 (`practice_stat.seen`, `correct`, `short_seen.seen_count`,
  `request.attempts`, `rerun_count`, `artifact.verify_failures`, `request_op.attempts`, `study_set.cursor`,
  `answered`, `right`, `practice_session.index`, and every flag of `clip`, `request`, `clip_progress`,
  `study_set_item` and `practice_session`); `artifact.local_state` defaults to `ABSENT` and `request_op.state` to
  `PENDING`;
- `saved_item.word` is NOT NULL DEFAULT -1, `SavedItemEntity.NO_WORD`, for a SHORT row (whose `segment` is the
  short's first segment), the "-" of server-contract 3.2's key;
- nullable stay: times of events that may not have happened (`sent_at`, `finished_at`, `completed_at`,
  `last_watched_at`…), what the computer reports (an older listing may leave it out), tri-states such as
  `study_set_item.correct` (not answered yet) and `request_op.audio_only` (RERUN only), and optional data.

The Kotlin entities match (non-null types; defaults equal to the SQL defaults). Schema 1 is regenerated (library
`5ee6c996…`, learning `a3a736eb…`). `SchemaConstraintsTest` (`:core:database`, plain SQL on the production builders)
failed 4 of 4 on the old schema (two SHORT rows, NULL counters, nothing refused) and passes; `SchemaV1Test`,
`LearningIdTest` and the device tests are green. No DAO existed yet beyond `count()`, so no query changed.

### I-16 One message-id allocator, declared SPI sets, and no double navigation (2026-10-11, WP-19)

Wave-1 review, architecture findings 10, 12 and 15 (first item):
- **Message ids.** `UserMessage.nextId()` (a process-wide counter in `:core:domain`) is the one allocator, and
  `UserMessages.post(kind, args): Long` (a default method, additive) posts under a fresh id and returns it; the
  shell's resolver uses it. `ShellUserMessages.post(message)` gives a message whose id is already current or waiting a
  fresh one, so consuming one message never consumes or hides another; the snackbar's timer is keyed on the id.
- **SPI sets.** `SpiSetsModule` (`:app`, next to the other app bindings) declares `Set<StartupTask>` and
  `Set<ClipRemovalHook>` with `@Multibinds`, so `StartupCheck` and the clip removal (WP-08) can inject them whether or
  not a core contributes yet; contributors only add `@Binds @IntoSet`. Without it the androidTest graph failed with
  `[Dagger/MissingBinding]` for both sets.
- **Navigation.** `AppNavigator.navigate(key)` does nothing when `key` is already on top of the current stack, and a
  started feed or a focused Practice that is already its tab's only entry is shown, not replaced: an equal key shares
  the entry's content key, so a second push stacked a duplicate over one `ViewModelStore`, and a replace cleared the
  shown entry's state with the entry it removed.
Proof: `ShellUserMessagesTest` and `AppNavigatorTest` (red 3 before the change), `GlobalTestSetTest.theSpiSetsAre…`.

### I-14 A word target whose clip is gone has its own message (2026-10-11, WP-19)

Spec 5.4 gives two notices: a clip target ("Ready to watch", "New on this phone") falls back to Home with "That clip
is no longer on this phone.", a word target inside the app to the Library with "That clip is no longer on your computer
or this phone." Both posted `CLIP_GONE`. `UserMessageKind` gains `WORD_CLIP_GONE` (appended; the shell's message host
is its one exhaustive consumer, architecture C-35), with the second sentence in `:app`'s strings, and
`TargetResolver` posts it for `NavTarget.WordLesson`. Design 9.23's list of one-shot messages and Appendix A.9 name only
the first; forwarded to DESIGN and ARCHITECT. WP-17 and WP-20 test their word-target fallbacks against it.

### I-11 Deviations of the contract freeze that the planning documents do not record (2026-10-11, WP-19)

Wave-1 review, architecture finding 17 and completeness WP-02 item 5 (WP-02 M2 hand-off deviations 3 to 5). These are
part of the frozen contract as merged; forwarded to ARCHITECT to fold into architecture 2.3, 4.1 and 21.5:
- `DataStoreModule` (`:core:datastore`) and `DaoModule` (`:core:database`) are frozen names like the four of work-plan
  4.1: `:app`'s end-to-end set replaces `DataStoreModule` with `TestDataStoreModule` (per-test preference files,
  because DataStore refuses two live instances on one file in a process), a **sixth** global test module beside the
  five of architecture 21.5, and `DaoModule` provides the DAOs from whichever databases `DatabaseModule` or
  `TestDatabaseModule` binds;
- `config/lint/lint.xml` ignores `InsecureBaseConfiguration` for `src/main/res/xml/network_security_config.xml` only:
  the computer's address is known only at run time, so the base configuration permits cleartext and
  `:core:network`'s guard confines it (architecture 5.2; `SECURITY.md`);
- `RequestFailureCopy.of`, `RequestFailureCopy.notificationLine` and `ProbeOutcomeCopy.of` take an Android `Resources`
  as their last parameter (work-plan 4.5 writes them without it): the copy lives in `strings_request.xml` and
  `strings_connection.xml` (work-plan 3.2), which a plain `object` cannot read without `Resources`;
- `SettingsRepository.awaitLoaded()` (a default method): the splash stays until the stored settings are read,
  because `settings` starts at the defaults (architecture 16.5).

### I-10 The `learning_id` callback overrides Room's connection callbacks (2026-10-11, WP-19)

Work-plan 4.7 (CR-01-A1) fixes what `LearningDatabase.LEARNING_ID_CALLBACK` does: a plain insert of
(`learning_id`, a random UUID) in `onCreate`, the same insert with `INSERT OR IGNORE` in `onOpen`. Room 2.8 declares
each callback twice, once with a `SupportSQLiteDatabase` and once with an `androidx.sqlite.SQLiteConnection`, and its
connection manager calls only the second; without a driver it passes a connection that wraps the support database,
and the default body forwards to the first. The callback overrides the connection forms, with a prepared statement
and bound values, so it runs the same way if the databases ever move to a driver. `onOpen` alone would already name a
new database; `onCreate` is kept as the plan writes it, and the open after it then changes nothing.
`LearningIdTest` (`:core:database`, Robolectric) proves one id that survives reopening, a version 1 file without the
row gaining one on open, and a new id for every new database; replacing `INSERT OR IGNORE` by `INSERT OR REPLACE`, or
dropping `onOpen`, makes it fail. `LearningIdOnDeviceTest` repeats the first case on the managed device, and
`GlobalTestSetTest.theInMemoryLearningDatabaseHasItsLearningId` covers the end-to-end set's in-memory builder.

## Media

### I-35 A paused player's position is read once its playback thread has answered (2026-11-27, WP-11)

`FeedPlayerPoolTest#becomingNoisyPauses` failed once in a full managed-device run with `expected: 567 but was: 576`: it
read the position as soon as the pool said paused, slept 500 ms and read it again. Media3 1.11.1 masks a pause on the
main thread: `playWhenReady` and `isPlaying` turn false at once and the pool's `playing` follows them in the same call,
but `currentPosition` reads the copy of the playback info taken at that moment (`ExoPlayerImpl.updatePlayWhenReady`,
`PlaybackInfo.copyWithPlayWhenReady`) until the playback thread has stopped the renderers and published where the audio
stopped (`ExoPlayerImplInternal.setPlayWhenReadyInternal`: `stopRenderers`, `updatePlaybackPositions`). The audio plays
on for that latency; the position then jumps once and stays.

On the managed emulator (2 vCPUs, host under other builds) the playback thread answered in 1 to 5 ms when idle and in up
to about 250 ms under CPU load; the old reading failed 3 rounds of 15 under load (`expected: 621 but was: 676`) and
every time with the playback thread held, while after a player message sent through the playback thread back to the main
thread the position never moved again (0 of 33 rounds).

The pool follows Media3's own state and cannot shorten the latency, so it is unchanged. The player tests read a paused
position after `waitForPlaybackThread(player)` and check what must not happen with `holdsFor` at every poll;
`becomingNoisyPausesWhereTheAudioStoppedWhenThePlayerAppliesItLate` holds the playback thread (`PlaybackThreadHold`) so
the late answer happens on every run.

### I-18 The feed keeps its pool of three players; DefaultPreloadManager is the measured fallback (2026-10-17, WP-11)

Architecture 11.2 asked WP-11 to evaluate Media3's `DefaultPreloadManager` as a drop-in for the pool's preparation and
to record decoders and memory while swiping. On the managed device (Pixel 9 API 36 ATD, software decoders), 50 swipes
over two-second shorts of a 320×240 H.264 clip, swipe to sound measured from `settle` to the platform's playout start:
pool of three p50 86 / p90 91 / max 96 ms with 3 video decoders, PSS 110 → 118 MB; one player with
`DefaultPreloadManager` (neighbours loaded 1 s ahead) p50 124 / p90 139 ms with 1 decoder; 1280×720 on the pool p90
93 ms, 3 decoders, PSS 112 → 118 MB. Both meet SC-08; the pool keeps the neighbours' decoders warm and the first frame
ready, so it stays. A short loaded while already current (a jump) starts with its video off and its neighbours wait
for it (p90 163 ms 4.5 s from a key frame), and players buffer local files 0.1 s before starting. If WP-25's phone
measurements show codec or memory pressure (AV1 720p on the test phone), the fallback is the preload manager with one
player, behind the same `FeedPlayer` (architecture 11.2). Proof: `:core:player` `SwipeTimingTest`,
`PreloadManagerEvaluationTest` (device log tag `PhonoPlayerQA`).

## Build and test infrastructure

### I-37 The release build's own checks: no tracking SDK, 40 MB, 16 KB pages, and version N and N+1 (2026-11-27, WP-19)

Work-plan WP-19 asks for X-AC1's dependency half, NFR-03 with `apkanalyzer`, the 16 KB alignment check and version N and
N+1 for the update test (X-AC7). `android/scripts/` is WP-06's in v1-core, so all of it is build logic
(`build-logic/.../release/`), applied by `phonotrainer.android.application` and `phonotrainer.android.test`:
- **`verifyReleaseDependencies`**, part of `check`, walks the resolved graph of `releaseRuntimeClasspath` and fails on a
  denylist of analytics, crash-reporting, advertising, telemetry-export and cloud groups (`TrackingSdkDenylist`). A
  group covers its subgroups; Play services and OpenTelemetry are narrowed to their measuring, advertising, messaging
  and exporter modules. The failure names the chain of modules that brought each one in. It is a denylist, not an
  allowlist: 7.2 already lists every artifact both ways (I-02), and most tracking SDKs carry an allowlisted licence
  (Firebase Apache-2.0, Sentry MIT), so the licence check alone would let them through. On the tree it checks 173
  external modules and passes. Proved by a ProjectBuilder test (a transitive `firebase-analytics` behind a harmless
  library fails it, with the chain) and once on the real app with `io.sentry:sentry:8.0.0` planted by an init script.
- **`verifyLicences`'s planted faults** run on copies of the real tree (`VerifyLicencesRealTreeTest`: the repository's
  notices, `:core:designsystem`'s licence texts and fonts, and a report made from the real 7.2). The task passes on them
  as they are, and each of the six faults of WP-19's proof makes it fail. The real `:app:verifyLicences` was also seen
  failing with `lucide-LICENSE.txt` removed.
- **`verifyReleaseApk`** finalizes `assembleRelease`, so every gate that assembles the release APK checks it with no new
  command: definition of done item 3, `make android-check`, CI's build job, the merges. It stays out of `check` because
  it needs the R8 build. It reads `apkanalyzer apk file-size` and `download-size` and fails above NFR-03's 40 MB, read
  as 40,000,000 bytes (the stricter, decimal reading) and applied to the file size. It runs `zipalign -c -P 16 -v 4`
  from the build tools the Android plugin uses (36.0.0; the newest installed otherwise). It also reads every 64-bit
  native library's `PT_LOAD` segments, the ELF half of 16 KB page support that zipalign does not see; 32-bit libraries
  are listed, not judged. It needs the SDK Command-line Tools and build tools 35.0.0 or newer.
- **Measured** on the unsigned R8 release APK of 63b62aa's app code: **9,249,240 bytes (9.25 MB) file, 5,236,164 bytes
  (5.24 MB) download**, 23 % of the limit. `zipalign -c -P 16 -v 4`: **verification successful**. Eight native libraries
  (`libandroidx.graphics.path.so` and `libdatastore_shared_counter.so` for arm64-v8a, armeabi-v7a, x86 and x86_64) are
  all stored uncompressed at 16 KB boundaries, with every loadable segment aligned to 16,384 bytes (the 32-bit ones
  too). Planted: a 5 MB limit fails on both sizes, and the same APK repacked without alignment fails zipalign (12
  entries BAD, the eight libraries among them).
- **Version N and N+1**: `-Pphonotrainer.versionCode` and `-Pphonotrainer.versionName` replace `app/build.gradle.kts`'s
  version in every variant of that build, through the variant API after the DSL; a value Android would not take fails
  the configuration. `stageReleaseApk` / `stageQaApk` copy the APK to
  `app/build/outputs/apk-versions/phonotrainer-<build type>-<versionCode>-<versionName>[-unsigned].apk`. The task is
  untracked, so Gradle never deletes the earlier version as a stale output. Each build type signs both runs with one
  key: release with `keystore.properties` (I-06), `qa` with the debug key.
- **The update test on the managed emulator** is `:qasmoke`'s `UpdateInPlaceTest` (I-36), black box on the R8 `qa` APK.
  Version N+1 travels in the test APK as an asset (`-Pphonotrainer.updateApk`, build-logic `UpdateApkAsset`). The
  self-instrumenting test process, which an update of the app does not kill, installs it with `pm install -r -S` fed
  through `UiAutomation.executeShellCommandRw`. The test checks that the install was an update (same `firstInstallTime`,
  later `lastUpdateTime`, N+1's `versionCode`). It also checks that the end of the first run, the "Color-vision
  friendly" palette (DataStore) and a link shared while unpaired are still there; the link is in the device queue's Room
  database and the share sheet finds it again as a duplicate. Green on the API 36 managed device (17.8 s, with
  `LaunchSmokeTest` in the same run). Without `-Pphonotrainer.updateApk` the test plugin passes `notClass` to the
  runner, because the managed device's results report a skipped JUnit assumption as a failure. Downloaded clips need a
  paired computer, so they stay in WP-25's update test on the emulator (with the host-side fake computer) and on the
  phone; `android/README.md` ("Version N and N+1") gives its exact steps.
- **No release key exists on the development computer** (the earlier computer's key is lost). Nothing here creates or
  commits one: release APKs are built unsigned until the owner creates the key and the ignored `keystore.properties`
  (architecture 20.5, delivery review D-20). WP-25 needs them before the first install on the test phone.

### I-36 `:qasmoke` runs server-contract 12's smoke on the R8 `qa` APK against the host-side fake computer, which its test task starts (2026-11-27, WP-19)

Architecture 21.6 has two smokes against the host-side fake computer:
- the black-box R8 smoke on the `qa` APK;
- server-contract 12's instrumented smoke (pair, probe, list, download and verify, upload, cancel, re-run, cancel,
  delete, unpair) on the debug build, as the drift check between `FakeComputer` and the server.

Both now run in `:qasmoke` on the `qa` APK. It runs the same client code as the debug build, minified, so one suite
proves the R8 rules and the drift. No debug-build variant is built.

The convention plugin `phonotrainer.android.test.hostcomputer` applies `phonotrainer.android.test`. It gives the `qa`
test variant the instrumentation argument `hostComputer`: a provider of a build service that the test task resolves when
it reads its inputs at execution time. A reused configuration cache entry still gets a new port. The service binds a
line harness on `127.0.0.1:0`, which the emulator reaches at `10.0.2.2`:
- `computer` starts `host_computer.py --port 0 --analysis-seconds 30` on first use. It answers the emulator's address
  and the seeded clip's id. The launcher is `python` on Windows, `python3` elsewhere, or `-Pphonotrainer.python`; the
  script finds the virtual environment itself.
- `pair` writes `pair` to the fake computer's input and answers the new code. A code lives five minutes and is single
  use, and the managed-device task reads its arguments before it boots the emulator. So each test asks for its own code
  right before typing it, instead of taking a printed code as a run argument.
- `jobs` writes `status` and answers the job count. A re-run replaces its job (server-contract 6.7), so a test sees its
  delete reach the computer when the count returns to its starting value.

The code goes only through the pipes and the socket, never to a file, an argument or the build's log. The fake
computer's throwaway path is hidden from every log line, as printed, as Python's repr prints it and with forward
slashes. Other paths of the computer, such as the repository's in a traceback, can still appear. Analyses take 30 s, so
a test can cancel a running upload; a cancel lands within one of the nine steps, about 3 s.

The service closes when the build ends, whatever its outcome: `quit` on its input, and the fake computer deletes its
throwaway directory. If it is still running 30 s later it is killed with its child process, and the directory may stay.
One failed connection is logged and does not stop the harness.

The suite has five tests and takes about 3 minutes on the API 36 managed device (`UpdateInPlaceTest`, I-37, joins them
only when a run passes `-Pphonotrainer.updateApk`):
- `LaunchSmokeTest`.
- `SyncAndWatchSmokeTest`: the address typed on Connect, a fresh code, the seeded clip's Library row, "Watch" enabled
  once its study pack is on the phone, the feed's progress moving.
- `LinkRequestSmokeTest`: a `video.example` link sent from "Add a clip"; the request page shows the analysis failure
  with the fake computer's refusal, and "Sent to your computer" done.
- `ShareFileSmokeTest`: the test APK's provider shares a two-second silent WAV; ANALYZING is seen current or done, then
  "On this phone, done at …". The provider's authority does not start with the app's package name, which the app refuses
  as its own (security review M-4).
- `UploadCancelRerunDeleteSmokeTest`: the upload cancelled from its request's page; "Try again"; the re-run cancelled
  and removed on Requests (opened from Home's status card while it is on the computer); the job count +1, +1, then back;
  nothing left in the Library's "In progress"; Settings > Your computer, connected, "Forget this computer…"; "No
  computer connected".

Test details:
- Dialogs are separate windows whose test tags are not exposed, so a dialog's button is found inside it by a text only
  the dialog shows.
- The app's strings are read by resource name; the `qa` shrinker keeps the names (checked with `aapt2 dump resources`).
- `POST_NOTIFICATIONS` is granted after `pm clear`.
- A milestone's spoken label is looked for among its node's words.

No keep rule was missing. Serialization, Hilt and its workers, Room, WorkManager's sync, download and queue work (send,
cancel, re-run, delete), Media3 and the forget all ran minified.

Not proven:
- That the unpair reaches the computer: the phone forgets either way (a WP-06 change request adds paired phones to
  `status`).
- Whether a request's progress came from the job channel or from the listing.
- Linux: only Windows has run the suite.

Server-contract 12 and architecture 2.3 and 21.6 now say this: each test asks for a fresh code instead of taking a
printed one as a run argument, the smoke runs in `:qasmoke` on the `qa` APK, the plugin has its row, and server-contract
12's sequence still sends no link while `LinkRequestSmokeTest` sends one on the reserved `.example` domain to the fake
computer's refusing downloader.

### I-33 A list of packages runs one package per Gradle run (2026-11-27, WP-06 follow-up)

`-Pandroid.testInstrumentationRunnerArguments.package=<a>,<b>` tested `<a>` only, on every system. The comma survives
cmd.exe and `gradlew.bat`: Gradle receives `<a>,<b>`. AGP 9.4.1 hands the runner arguments to its test engine
(`com.android.tools.androidtest:android-test-engine:1.0.1`) as one system property, `android-test.instrumentation-args`,
joined as `key=value,key=value`. The engine's `AndroidTestConfiguration` splits it at every comma, then at `=`, and
keeps only the pieces with two parts, so `<b>` is dropped, and so is any value that contains `=`.

`gmd_lock.py` therefore runs a `package` or `class` list as one Gradle run per item, under one hold of the lock, and
returns the first failing status. It refuses other lists (`notPackage`, `notClass`), values with `=` and two lists in
one command before it takes the lock. Each run rewrites the module's reports; the console keeps every run's results. A
bare `pixel9Api36DebugAndroidTest` also runs the device tasks of `:core:player`, `:core:requests` and `:core:sync`;
`:app:pixel9Api36DebugAndroidTest` is the task for an end-to-end area (README "Build and test", AGENTS.md section 4).
Proof: `e2e.smoke,e2e.connect` ran as two runs, 32 and 7 tests, exit 0.

### I-32 The probe machine's deadlines are elapsed time, so the end-to-end clock no longer holds them (2026-11-27, WP-07 follow-up)

In the end-to-end graph, after `FakeComputer.reachability = Unreachable` and `status.checkNow()`, the status stayed
`Checking`. `StatusEngine` armed its timer with a coroutine `delay` (elapsed time) but sent a bare `Tick`, and
`ProbeMachine.tick` compared the deadline with `Clock.now()`. `TestClockModule`'s `TestClock` only moves when a test
moves it, so the deadline never came and every tick re-armed the timer. A device run with a seeded library showed
Connected, `Checking` 3 s later, and nothing more in 20 s, with the test clock still at 09:00:00Z. Without a library,
the probe of a `CONNECTED` sync pass hid the bug. On a phone, a clock set back an hour held `Checking` for an hour
(SC-10).

Since WP-07's fix, `MachineInput.Tick(due)` names the deadline its timer was armed for, and that deadline is reached
whatever the wall clock says. On the device the re-probe then ran 5.0 s after the first failure, and `NotReachable`
followed 3 s later.

Consequence for end-to-end tests: the 30 s and 2 min probes now come on elapsed time while a test keeps the app in the
foreground (before, they also waited for the test clock). Each probe says hello, and hellos count toward the fake
computer's 20 a minute on the frozen clock (I-05, I-23). The smoke area (with its fifty-clip hello budget), the connect
area and `LibraryLastSyncTest` passed with it; the other areas were not run with it before its merge.

### I-26 The accessibility sweep walks every destination, and leaves out only reported defects (2026-11-27, WP-19)

SC-12 asks for no unlabelled control and no target under 48 × 48 dp "on every screen". The screen tests run
`A11yAudit.assertClean` on what is composed. On a device, a lazy list composes only the rows in view, and touch bounds
are neither cut by a clip nor smaller than 48 dp for a node laid out at 0 dp, so `assertClean` cannot see a control
nobody can reach.

`A11yAudit` (`:core:testing`) gains `scrollingProblems` and `assertCleanScrolling`. Each scroll container of the screen
(a pager excepted, its pages are other content) is walked from its start to its end and put back, auditing at every step
and walking each container that comes into view:
- a node its container hides (empty bounds) is measured when it shows, and reported when no step of the walk ever shows
  it (what holds it clips it wherever it scrolls), nodes on a pager's other pages excepted;
- a clickable node laid out at 0 dp in either dimension is always reported;
- a walk cut short by its limits (60 steps per container, 40 containers) is a problem, never a silent partial audit;
- a step of a container that is not lazy stops at its end, so no scroll is left over for the container around it (nested
  scrolling would turn a pager's page);
- with `roles`, a clickable node must say what it is: a role, an editable text field, or the label of its click (the
  short's one node reads "double-tap to pause", A-04).
`assertClean` is unchanged, so no screen test changes.

The sweep is `e2e/a11y/` on the real shell. `UnpairedSweepTest` audits every destination, tab, dialog and sheet a phone
that never paired reaches, plus the shell's notice and the share sheet in each phase and dialog a phone reaches alone: a
link, text with no link, a file type the computer cannot analyze, a file being added and "Stop adding this video?", and
a link added with TalkBack on so the sheet stays. `SeededSweepTest` audits the states that need a computer, seeded
through `TestSeeder` (I-23): clips, today's set and its question, the coach marks, the uptalk chip's "What's this?",
pairing, requests and their "Cancel this request?", and the "Connect again" banner. There is one test per destination,
each problem named by its state. `SweepCoverageTest` fails when a navigation key registered in `PhonoNavSerialization`,
or a tab's root, is named by no `@Sweeps` test.

Rules of the sweep:
- Every state a test names is seeded so that it shows and is waited for; none is audited only if it happens to show. The
  one state a device can withhold is the notification question (F-23), asked only while the permission was never asked.
  It has its own tests, which skip with an assumption saying why where another area of the run already allowed
  notifications. The other tests answer it in the settings before the app starts, so it never covers their states. A
  playing short is paused before its card is audited.
- While a modal window (a dialog, a bottom sheet) is open, only it and the popups over it are audited: what lies beneath
  is out of everyone's reach and is audited in its own state. A sheet that opened half way is expanded for the audit, as
  a learner drags it up, and put back.
- Material 3's own controls whose semantics an app cannot change (a modal sheet's scrim and drag handle, the items of a
  `DropdownMenu`) are exempt from the role check only (`MaterialChrome`); their labels and sizes are audited.
- Contrast is not measured on screen: every colour comes from the design system's tokens, whose pairs `PaletteGatesTest`
  (`:core:designsystem`) checks.
- `KnownDefects` may leave out only a defect reported to its owner with a change request and a failing test, naming the
  controls by their owners' tag builders, and an entry is removed when its fix is merged. It is empty: the three defects
  the sweep found are fixed and merged (CR-A11Y-1 PhonoSheet's unlabelled drag handle and CR-A11Y-3 Home's chips at
  0 × 0 dp, I-30; CR-A11Y-2 controls without the focus ring, I-31), and the sweep and the keyboard walk check those
  controls again.

A-13 is `KeyboardTraversalTest`. Tab, Shift+Tab and D-pad key events sent through the instrumentation walk Home, the
Clip page and Settings. Each stop follows the previous one in reading order, says its focus ring is on
(`FocusRingShown`) and shows the `focus` colour around it on a screenshot, and the walk reaches every enabled control,
those past a shelf's edge included. Shift+Tab goes back from Settings' second control to its first, and each of five
D-pad presses moves down Settings and is checked.

`ExtensionFallbackTest` is work-plan 4.4's one assertion per extension point: with nothing bound (each test first
asserts its `Optional` is empty), each slot shows its v1-core fallback.

A run killed while it holds the managed device leaves AGP's count of active devices
(`~/.android/avd/gradle-managed/active_gradle_devices`, `MDLockCount 1`) behind. Every later run of every copy then
waits 600 s and fails with "Could not acquire device lock". With no emulator running, `MDLockCount 0` restores it (seen
on 2026-11-27 after the session of 2026-11-14 was cut mid-run; `cleanManagedDevices` would also delete the AVD).

### I-25 The cross-area flows check X-AC1 with a ledger of the client's calls (2026-11-27, WP-19; CR-NET-XAC1)

Spec X-AC1's first half (only the fake computer's address is ever contacted) is checked in the end-to-end set with an
OkHttp `EventListener`, `e2e/di/NetworkLedger`. `:core:network-api` gains the qualifier `@ComputerCallObserver` (a
frozen file, additive), and `TestNetworkModule` binds `@ComputerCallObserver EventListener.Factory` to the test's ledger
(one per test component). `:core:network` declares the binding as optional (`NetworkSeams`, `@BindsOptionalOf`), and
`ComputerHttp.create` adds the observer's listener after the guard's for every call of every derived client, so the
ledger hears only what the cleartext guard allowed. OkHttp runs a WebSocket upgrade with `EventListener.NONE`, so the
job channel's client adds `ObservedUpgrade`, an application interceptor after the guard and the signer that reports the
upgrade's connection and request to the observer. No build of the app binds an observer; release has the guard's
listener alone.

The ledger records every connection (address) and every request (address, method, target, and whether it carried PT1's
`Authorization`). In every end-to-end test it refuses, with an `IOException` before the socket connects, any connection
it does not admit: the loopback interface the test's computers listen on, and one computer outside the emulator that the
run names, either with the instrumentation argument `hostComputer=<host>:<port>` (the host-side fake computer of
server-contract 12 at 10.0.2.2, for an end-to-end run against it) or with `NetworkLedger.admit` in the test. So no test
reaches the emulator's host or the network behind it unless it names that one computer, at that port (spec D-36).
Architecture 21.6's smokes against the host-side fake computer run in `:qasmoke` instead (I-36), outside this set; there
`hostComputer` is the address of the build's harness. `assertOnlyContacted(computer, checked)` ends each cross-area flow
and `PairingOnDeviceTest`. It holds when the ledger hears the client, every connection and request went to the
computer's address (unsigned `hello`s to addresses being checked are allowed), nothing was refused, and every request
the computer recorded was heard, so it cannot pass on a ledger that heard nothing. `OnlyTheComputerTest` proves the
check itself.

The check has no fallback: without `NetworkSeams` the ledger hears nothing and every flow fails with that reason.
CR-NET-XAC1 was therefore applied to WP-05b's `:core:network` in the round that merged the flows (`CallObserverTest`
covers the client with and without an observer). A JUnit assumption could not stand in for it anyway: on the managed
device the runner's results report an `AssumptionViolatedException` as a failure, not a skip (seen in WP-19's flows run
of 2026-11-27). No check was added at the end of every end-to-end test through `PerTestIsolation`, because a JUnit
`RunListener` cannot fail a test; the refusal holds in every test instead. The `EventListener` sees only OkHttp; WP-25's
`-tcpdump` capture covers all traffic (21.7).

### I-24 The queue torture suite runs on the real stack, and what it found (2026-11-27, WP-19)

Spec 7.12's automated part (architecture 21.5 and 21.7; work-plan WP-19 Covers) is `app/src/androidTest/.../e2e/queue/`:
one class per item, named after it (`Qt02ReconnectionTest` to `Qt14LibrarySwitchTest`, and `F23ReadyNotificationTest`
for F-23-AC1 and F-21-AC8), on the global test set with every repository real. `QueueWorld` gathers what a test touches;
`QueueRobot` drives the learner's side (another app's share through the system, "Add a clip", Requests, the Library, the
feed through WP-17's robot, the shell's notices) and the computer's knobs, and asserts both what the learner sees
(string resources and test tags, in a node's text or in the content description of a node that speaks for its children:
Requests' connection line and the Library's rows) and what the computer received (`FakeComputer.requests`: order, keys,
`Range`, statuses, signatures). `FakeComputer` needed no new fault. QT-1 and QT-13 stay with the [emulator] kit
(`torture.py`); QT-4's Wi-Fi drop is the scripted network plus `stallUpload` and `TestTime` (I-05).

Choices that keep the suite deterministic:
- after a share the sharing app is on top, so the robot brings PhonoTrainer back with its launcher intent before it
  reads the app's screens;
- each "Add a clip" starts from Home's root. On the baseline a second `AddClipKey()` pushed over "See requests" shared
  the first entry's content key and showed its "Added" panel (WP-22's defect, `e2e/flows/AddClipFromRequestsTest`); "See
  requests" now takes the form's place (`RequestsRoutes`, WP-22), and the robot keeps its clean start;
- `SyncController.syncNow` only asks for a pass, so a test waits for the pass by what it sends: `listedPasses()` runs
  passes that reach the listing one after the other, and `probedPasses()` passes that the status stops at their probe
  (`hello`; "Connect again", "A different computer answered"). Passes are serialized, so once the last one has listed or
  probed, every earlier one has ended with whatever it sent. A test changes the computer only once the passes already
  asked for are over. QT-8's send path waits this way for the pass the first job's channel event asked for, then revokes
  the phone as the learner taps "Analyze" (`addLink(beforeSubmit)`): a listing made after the revocation heard it first,
  and the link was never sent (once in three runs);
- QT-2, like QT-1, starts with no pass in flight: it cuts the computer only after two listed passes. A pass already
  waiting on the computer when it goes out of reach goes on from where it was once the computer answers. Its links step
  came before the requests were made, so its transfers step can start the waiting upload before the next pass sends the
  links (a link behind the video once in four runs, with QT-2's 96 KB file). Spec 7.7 allows this: links are sent as
  soon as a pass runs and never wait behind an upload (the upload work runs outside the pass), and the computer analyzes
  in arrival order. A file of real size is still uploading when the links arrive, so they reach the computer's line
  first. QT-2 checks the order of a reconnection with no pass in flight, which is the case its acceptance describes;
- the "one notice" checks count after the learner dismissed every notice (`dismissNotices()`, "Dismiss" on each
  snackbar). The shell shows one message at a time, for 10 s, and keeps the others waiting behind it, so a second notice
  is counted only once the first is gone. The extra passes run between two such dismissals;
- the automatic re-runs of QT-5 and QT-12 come from time passing, not from "Sync now": the restart closes the job
  channel ("Checking"), and the test moves `TestTime` by the re-probe delay of spec 7.5 (`ConnectivityRules.RE_PROBE`,
  5 s). The probe that finds the computer starts what follows: the job channel's snapshot, and the pass of the move to
  "Connected". A window that only a race opened (a second report of an interruption while its re-run waits) is made
  deterministic instead: the restarted computer answers the first re-run with a server error, so the re-run waits for
  its retry (the retry schedule's first wait, also moved on `TestTime`);
- the managed-device task is UP-TO-DATE when nothing changed and then runs no test, so a repeated run passes `--rerun`;
- QT-9's resume is automatic (the download run appended behind the cut one, or the next pass), so the test asserts the
  order of the clip's availabilities and the verified bytes, not a pause between the cut and the resume;
- a request's states and a clip's availabilities are recorded from the repositories' flows, from their first value on
  (`recordStates`, `recordAvailability`), not polled, and read only once the recording caught up with what the
  repository gives now (it hears of a write a moment after a direct read sees it: QT-9 once read the recording before
  its last value arrived). Room can still fold two quick writes into one emission, so a state that lasts only between
  them can be missed: QT-5's check that no "Needs attention" notification was posted backs its check of the states.

On baseline 63b62aa, four tests failed on defects of the real stack. The queue lane reported each to its owner with a
candidate fix proved against this suite. The fixes that were merged came through the owners' follow-up branches,
FOLLOWUP-TRANSFERS (WP-08, WP-09, WP-22) and FOLLOWUP-STUDY-HOME (WP-17), each with its own regression tests, and were
merged before this suite:
- the same interruption reported twice (by the listing and by the job channel's snapshot, or by a later listing while
  the re-run waits for its retry) counted as two: the request went to "Needs your attention" and was notified before its
  automatic re-run was sent (QT-5's second test). `RequestMachine` (WP-09) now takes another error report of a job whose
  re-run waits in the outbox as the same failure;
- the job channel's snapshot, ordered by job id (server-contract 7), queued the automatic re-runs in that order rather
  than the order the computer accepted the jobs (QT-12). `QueueReconciler.onJob` (WP-09) now leaves an interruption to
  the listing, which takes this phone's jobs in acceptance order, and the pass the channel's report asks for lists at
  once. Ids made within one second differ only in their random ending, so QT-12's id order comes from the fake
  computer's seeded random stream: the same in every run, but not chosen. A `FakeComputer` knob that pins the endings
  (`nextJobIdEndings`, a change request to WP-05a) would make it deliberate; it is pending, so QT-12 still relies on the
  seeded ids;
- a send refused with `credential_rejected` left the status "Connected" while the job channel lived, so the queue never
  showed "Connect again" (QT-8's second test). `SyncOrchestrator` (WP-08) now runs the probe after a blocked send, as it
  already did after a refused listing;
- the feed kept its lease on the clip after the learner went back Home (the Watch stack keeps a started feed), so a clip
  deleted on the computer stayed until another feed replaced it (QT-10). `WatchViewModel.setVisible` (WP-17) now
  releases the lease while Watch is not visible (I-28).

A fifth defect has no deterministic end-to-end test: the replaced job's `deleted` event, which the computer sends as it
answers a re-run, removed the request when it came between the operation's end and the request's move to the new job
(`QueueSender.rerun`, `QueueEvent.JobGone`, WP-09). QT-12 met it while it still drove "Sync now" every second (two of
its three requests left). WP-09's fix moves the request to the new job before its re-run ends, and `JobGone` names its
job, so it ends only a request still on that job with no re-run of it waiting; `:core:requests`' `RequestMachineTest`
and `QueueFlowsTest` are its regression tests.

Run times of `e2e.queue` (15 tests, managed device `pixel9Api36`, aosp-atd API 36 on WHPX on the Windows development
computer, two other lanes building), with the queue lane's candidate fixes applied: three runs of the final suite, 15 of
15 each, the Gradle task taking 1 min 57 s, 1 min 52 s and 1 min 53 s (92 s, 93 s and 93 s in the tests). Before the
recordings waited to catch up, one run in three found QT-9's read race above, and before QT-8's send path drained its
passes, one run in three found its race. Without the fixes, the suite takes 4 min 23 s and 11 of 15 pass. With the
merged WP-08 and WP-09 fixes, an earlier copy of the suite (ed1af9a) passed 14 of 15 on FOLLOWUP-TRANSFERS' branch, all
but QT-10; `Qt10DeletedWhileOpenTest` failed before WP-17's fix and passed after it.

### I-23 The area tests seed through `TestSeeder`, and each test starts with no clip files (2026-11-02, WP-19)

The Watch, lesson and Learn areas wrote their clips into the library database and `filesDir` themselves
(`WatchSeeder`, `LessonSeeder`, `LearnSeeder`), because the sync engine (WP-08) was not in their baselines (work-plan
2.4). It is merged, and they now seed through `TestSeeder` (`e2e/support/`), so nothing reaches the phone behind the
app's back:
- `seedAudioClip(title, clipData)` puts one finished audio clip on the test's fake computer whose clip data is WP-12's
  fixture of the test's choosing (`FixtureClips.of(variant)`, `FixtureClips.synthetic(words, phrases, seed)`), with a
  silent mix one second longer than the clip, and brings it to the phone through pairing, a sync pass and the
  indexer. The fake computer's own content stops its audio at 30 s; the feed plays every short of a two-and-a-half
  minute clip.
- `addDialogue(id)` is a dialogue track arriving (F-06-AC13): the computer finishes the job again with the same clip
  data and mix plus a dialogue WAV (a new revision of the job), a sync pass downloads it, and the call returns once the
  clip's media has the verified file.
- `bringToPhone(ids)` pairs if needed and syncs clips already on the computer (the Library's catalogue, I-22).

While it waits, the seeder releases the work the stack schedules, but no longer the periodic sync
(`WorkDriver.runEnqueued(periodic = false)`). Released at every 100 ms poll, each periodic pass said hello to the
computer, which allows 20 a minute (server-contract 4.7) on a clock that only tests move (I-05): seeding one clip
finished first, but the Library's fifty clips never arrived, the sync paused "not connected" behind
`429 rate_limited`. `GlobalTestSetTest` seeds fifty clips with fewer than 20 hellos; before the change it timed out.

Seeding pairs the phone, which the old helpers never did; the areas' tests pass paired. Every test's fake computer
hands out the same job ids (one random seed) and every test's library database is new, so the files a sync pass
downloads would outlive their rows and sit under the next test's ids (the old helpers deleted their own files).
`PerTestIsolation.testStarted` now deletes `filesDir/clips` before each test, as it renews WorkManager;
`GlobalTestSetTest` checks the deletion and the seeder's audio clip, shorts, mix length and late dialogue track.

The share tests (WP-23) and `:core:requests`' audio-extraction test (WP-09) make their MP4s with WP-11's
`SyntheticMedia` (`:core:testing`, an `androidTestImplementation` of `:app` and `:core:requests` without Robolectric,
as `:core:player` has it) instead of their local copies, `SyntheticClip` and `SyntheticVideo`. `SyntheticClip` still
stamped the end of its AAC track with the video clock, the defect `SyntheticVideo` lost on 2026-11-02 (a "2 s" clip
was about 9.5 s long).

### I-21 End-to-end runs keep WorkManager's foreground service off (2026-11-02, WP-19; CR-FGS-1)

A managed-device run of `HomeAreaTest.aChipOpensTheChangeModeWithAsManyShortsAsItSays` died with
`InvalidForegroundServiceTypeException: Starting FGS with type none ... targetSDK=36 has been prohibited`, thrown by
`Service.startForeground` from WorkManager 2.12.0's `SystemForegroundDispatcher.handleNotify` while it handled an
`ACTION_NOTIFY`; the same test passed in other runs. Every `ForegroundInfo` of the app carries
`FOREGROUND_SERVICE_TYPE_DATA_SYNC`, and the merged manifest declares the service with `dataSync`, so no app code asks
for type "none". The dispatcher keeps its `ForegroundInfo` map and current work id without synchronisation, because it
expects every call on the main thread: in the app, WorkManager's task executor posts the end-of-work callback
(`onExecuted`) to the main looper. `WorkManagerTestInitHelper`'s task executor runs that "main-thread" callback inline
on the worker's thread instead. When a visible download promoted itself and ended within milliseconds (a run appended
behind the one that had fetched everything), `onExecuted` emptied the map on the worker's thread while the main thread
was between reading the current entry and OR-ing the types of the map's entries, so the union was 0 and Android 14+
refused it. In the failing run the download run promoted at 10:34:06.941, ended at 06.958 and the service died at
06.970. A phone cannot reach this state: there both sides run on the main thread, one after the other.

Two changes:
- WP-08's download worker enters the foreground only as its first file starts, so a run with nothing to fetch never
  starts the service (spec F-23; it also removes a needless start and stop of the "Transfers" notification on phones).
- `HiltTestRunner` disables `androidx.work.impl.foreground.SystemForegroundService` for the e2e run and restores the
  component's default state when the run finishes. A worker's `setForeground` then completes without a service, and
  the work goes on as if Android had granted it. `e2e/smoke/ForegroundWorkTest` runs work that enters the foreground and
  ends 0 to 24 ms later, 120 times: without the runner's change the process died with the same exception from the
  same line, at the 67th run in the lane's run and at the first in WP-19's; with it the test passes and the service
  never starts. The race depends on timing: a variant of the test with the v2 compose rule and a JUnit `Timeout` rule
  went through all 120 runs once without the change, so the test keeps its shape.

A component's enabled state is kept by the system, not by the process: if the instrumented process dies before the
runner's `finish` (a crash the runner does not survive, or a killed process), the service stays off on that install,
and `adb install -r` keeps it off. Uninstalling the app clears it (AGP's managed-device and connected runs uninstall
the APKs after the run unless `android.injected.androidTest.leaveApksInstalledAfterRun` is set), and so does
`adb shell pm enable com.mapineda48.phonotrainer/androidx.work.impl.foreground.SystemForegroundService`. Enabling it
again at the start of the next run would change nothing, since the runner disables it there; no API makes the state
last only as long as the process.

The foreground service itself is proved where WorkManager runs with its own executors: `:core:sync`'s
`DownloadOnDeviceTest` and `:core:requests`' `UploadOnDeviceTest` on the managed device, and WP-25 on the phone.
Rejected: swallowing the exception in the runner's `onException` (the same race can also throw
`ConcurrentModificationException`, and it would hide a real `ForegroundInfo` without a type), and a custom task
executor (`WorkManagerTestInitHelper` fixes the main-thread executor to a synchronous one in every `ExecutorsMode`).

### I-20 Each end-to-end test's application scope ends with the test (2026-10-18, WP-19; CR-WP08-5)

Every end-to-end test builds a new Hilt component, so each test has its own `@ApplicationScope`, and nothing cancelled
the scopes of earlier tests. With the real sync engine (WP-08) that matters: the seeder's download worker goes on with
the second track and the video after the clip is "On this phone", and earlier components' foreground sessions keep
reacting (passes, `cancelUnpaired`) during later tests. Together with I-04's listener, which closed the previous test
WorkManager's database before each test, this crashed the instrumented process part-way through the suite ("Database
is closed" inside WorkManager's `Schedulers.registerRescheduling`; 39 tests ran on WP-08's branch, 46 in the
verifier's run). Two changes in `e2e/di/`, both from WP-08's change request:
- `TestCoroutinesModule` replaces `CoroutinesModule` (`:app`) with the same three bindings (the application scope on
  the default dispatcher, the IO and default dispatchers). The scope it provides is registered with
  `PerTestIsolation.track`, and `PerTestIsolation.testFinished` cancels it before it closes the test's fake computers.
- `PerTestIsolation.freshWorkManager` cancels the previous test WorkManager's work instead of closing its database. A
  worker of the previous test may still be finishing, and WorkManager writes its end into that database. The new test
  still gets a new, empty in-memory work database, so I-04's isolation holds.

This adds one module to architecture 21.5's global set. It changes no repository and no production binding: the
replaced module's bindings are identical apart from the scope's cancellation.

### I-15 `StartupOrder` is kept by an R8 rule, proved with AGP's own R8 (2026-10-11, WP-19)

Wave-1 review, architecture finding 8: `@StartupOrder` is read by reflection from each `StartupTask`'s class, the tasks
are reached only through Hilt's generated code, and in R8's full mode (AGP 9's default) an attribute such as
`RuntimeVisibleAnnotations` stays only on classes a keep rule matches. The annotation stays (no contract change);
`app/proguard-rules.pro` keeps it on every annotated class that survives shrinking
(`-keep,allowobfuscation,allowshrinking @…StartupOrder class *`, so the class may still be renamed or removed when
unused) and keeps the annotation type with its value.

`StartupOrderR8Test` (`:app` unit test) runs the R8 that builds the release (9.4.24, inside AGP's
`com.android.tools.build:builder` artifact, added to the catalog as `android-builder` and used non-transitively in
`testImplementation` only) in full mode, with the release build type's own configuration files (AGP's
`proguard-android-optimize.txt` and `proguard-rules.pro`, passed in by `:app`'s build file after
`extractProguardFiles`), over two fixture tasks reached the way Hilt reaches the real ones and the real `StartupOrder`
and `StartupTask` classes, then loads the shrunk classes and reads the orders. Without the app's rules both orders are
lost (`null,null`), which is the control; with them they are `20,10`. Removing the class rule makes it fail; the
`@interface` rule alone is not needed today and is kept as a guard. `:qasmoke` cannot see this until WP-08's
`StartupCheck` exists, because no class of the app carries the annotation before then.

### I-13 One app root and one screen-test harness (2026-10-11, WP-19)

Wave-1 review, architecture findings 5 and 6: the theme and the accessibility locals were set up only in
`MainActivity`, so the share sheet's `ShareActivity` got the system's dark mode, the Standard palette, no TalkBack and
no reduced motion, and `:core:testing` had none of the Robolectric and Compose rules work-plan 4.6 promised.
- `PhonoAppRoot(settings, ipaReading, reducedMotion, talkBackOn, content)` turns `UserSettings` into `PhonoTheme`
  (in-app appearance, palette, patterns) and provides `LocalReducedMotion`, `LocalTalkBackOn` and `LocalIpaReading`,
  with one reduced-motion value for both `LocalReducedMotion` and the theme's motion. `MainActivity` uses it; WP-23's
  `ShareActivity` wraps its sheet in it with the injected `SettingsRepository`'s settings (window effects stay with
  each activity). It lives in `:core:ui`'s `ui/extension/` package, the integrator's row in the one module that
  `:app`, the features and the test harness can all reach; forwarded to ARCHITECT, who may give it a row of its own.
- `:core:testing` gains `PhonoScreenRule` and `ScreenVariant`: the Compose `v2` rule (effects on a
  `StandardTestDispatcher`), content set inside `PhonoAppRoot`, variants switched on the content already set (font
  scale through `LocalDensity`, light or dark, Standard or colour-vision-friendly, TalkBack, reduced motion),
  `ScreenVariant.MATRIX` (design 11: 3 font scales × light and dark × both palettes) and `REQUIRED` (architecture
  21.1: font scale 2.0, light and dark), and `checkEach`, which runs the screen's checks and `A11yAudit` at every
  variant and names the variant in a failure. `PhonoScreenRuleTest` proves the locals per variant and the audit;
  with the harness drawing a plain `PhonoTheme` and no audit, 2 of its 3 tests fail. `A11yAuditTest` moved to the
  `v2` rule.
- To reach the root, `:core:testing` depends on `:core:ui`. Architecture 2.2 rule 3 lists the modules a testing module
  may use; `:core:ui` is not an implementation module and adds no cycle (a module's tests may see its own main code
  through `:core:testing`), so the dependency guard's list gains it. Forwarded to ARCHITECT for rule 3's text.
WP-03's own tests (`ThemeTest`, `ComponentsTest`, `PrimitivesTest`, `PlaceholderA11yTest`) keep their rule until WP-03
moves them; feature WPs write screen tests on `PhonoScreenRule` (AGENTS.md section 5).

### I-09 Two lint analyses at a time inside the Gradle daemon (2026-10-11, WP-19)

Lint runs in the Gradle daemon (AGP's default), sharing the 3 GB heap of architecture 2.4 with R8, D8, KSP and javac.
AGP admits `max(1, floor(0.75 × heap / reservedMemoryPerTask))` lint analyses at once, which is four with the default
512 MB. From-scratch runs of `check lintDebug assembleDebug assembleRelease --rerun-tasks` began to fail on lint's own
Kotlin (K2) resolution: "Unexpected failure during lint analysis … Error while resolving FirRegularClassImpl from
RAW_FIR to COMPILER_REQUIRED_ANNOTATIONS" (or `SUPER_TYPES`), each time on a different, unchanged test file
(`AndroidBundledAssetsTest.kt`, `DependencyShapeTest.kt`, `HiltTestRunner.kt`). The task passes when it runs alone.
The failures grew with the tree: 2 of 3 runs at w1-wp19a, 0 of 1 at w1-wp02m3, and 3 of 3 once WP-03 was merged. A GC
log of a failing run shows the daemon's heap full, with G1 Full (compaction) pauses from 3,071 MB. A full collection
clears soft references, and the analysis keeps its resolved declarations behind soft references. That fits a
declaration found back at `RAW_FIR` in the middle of a lazy resolution, although lint hides the inner cause.
`android.experimental.lint.reservedMemoryPerTask=1g` in `gradle.properties` admits two analyses at a time. The heap
settings and the bound of about 6.5 GB per copy do not change, because the daemon's peak goes down, not up. With it,
2 of 2 from-scratch runs passed, each about half a minute longer. Running lint out of process was rejected: each
worker would add its own heap, outside the per-copy budget that lets four copies build at once. If the crash returns
as the tree grows, the next step is `1536m` (one analysis at a time), measured the same way.

### I-08 The end-to-end address policy is the release one plus `127.0.0.1` (2026-10-11, WP-19)

Architecture 21.5 asks `TestNetworkModule` for "an `AddressPolicy` that also allows loopback". A `@TestInstallIn`
module cannot be uninstalled per test, so whatever it accepts is what every end-to-end test of every area runs under,
including the cleartext-confinement proof (X-AC6). The test policy therefore does not restate the rules of
architecture 5.2: it calls `NetworkPolicyModule.addressPolicy()` (the release `:core:network` binding) and admits one
more host, the literal `127.0.0.1` the in-process fake computer listens on. Private and link-local ranges behave
exactly as in a release (10/8 with the emulator's 10.0.2.2, 172.16/12, 192.168/16, 169.254/16), and a host name never
passes, however it begins. `GlobalTestSetTest.theAddressPolicyIsTheReleaseOnePlusLoopback` pins both the vectors and
the agreement with the release policy. This relies on `NetworkPolicyModule.addressPolicy()` staying a public,
parameterless function; if `:core:network` changes that shape, the `:app` test sources stop compiling at the merge,
and the integrator moves the delegation to the new form rather than copying the rules.

### I-07 The app holds okio at the version OkHttp needs (2026-10-11, WP-19)

The end-to-end fake computer is OkHttp's MockWebServer running inside the app's process, and the app's runtime
classpath decides the version of every library the test APK shares with it. At B1 the app's only okio comes from
DataStore (3.9.1), while OkHttp 5.5.0 needs 3.18.1 (`okio.Socket`): the first test that served a request crashed the
whole instrumentation run with `NoClassDefFoundError`. `:app` now carries a dependency constraint on
`com.squareup.okio:okio` 3.18.1 (catalog `okio`, kept equal to what the `okhttp` version asks for). It adds no library
and is what the release classpath becomes anyway once `:core:network` brings OkHttp (WP-05b); notices 7.2 lists okio
3.18.1. When a later OkHttp needs a newer okio, the same crash names the class, and the catalog's `okio` moves with it.

### I-06 Release signing reads `keystore.properties`, or the file a Gradle property names (2026-10-10, WP-19)

Architecture 20.5 fixes the ignored `android/keystore.properties`. The build-logic function `configureReleaseSigning`
reads it through a Gradle provider, so the configuration cache tracks its content and its absence, and signs only the
`release` build type; `qa` keeps the debug key whatever the file says. `-Pphonotrainer.keystoreProperties=<path>`
points at a file elsewhere, which lets a check sign a release with a throwaway key kept in a temporary directory,
writing nothing into the working tree. A file that lacks one of its four keys, or names a keystore that does not
exist, fails the configuration with a message that names neither path nor secret.

### I-05 The end-to-end computer's clock is frozen and moves with the phone's (2026-10-10, WP-19)

`FakeComputer` defaults to a running clock. In `:app`'s end-to-end tests the phone's clock is `TestClock`, which only
moves when a test moves it, so a running computer clock would drift away from the phone's and a long test would fall
out of the signature window for reasons unrelated to the code under test. `FakeComputerModule` therefore starts each
test's computer with a clock frozen at the `TestClock` instant, and `e2e/support/TestTime` moves both. Code expiry,
rate-limit windows and upload idleness pass exactly when a test says so (QT-4 advances time to make the computer
abandon a stalled upload).

### I-04 Every end-to-end test gets a fresh WorkManager and a Hilt-aware worker factory (2026-10-10, WP-19)

Architecture 21.5 initialises the test WorkManager in the runner, once per process; its work database would then carry
requests from one test to the next, and its workers would be created without the running test's Hilt bindings. The
runner adds a JUnit listener (`e2e/di/PerTestIsolation`) that installs a new test WorkManager before each test and
closes every fake computer after it, and the WorkManager configuration uses `e2e/di/TestWorkerFactory`, which looks up
the running test's `HiltWorkerFactory` through an entry point each time it creates a worker. `e2e/support/WorkDriver`
releases enqueued work (constraints, initial delay, period) on demand.

### I-03 `:qasmoke` instruments itself and only its `qa` variant exists (2026-10-10, WP-19)

The `qa` build type of `:app` is `release` (R8, resource shrinking, not debuggable) signed with the debug key, with
`matchingFallbacks = release` for the libraries. `phonotrainer.android.test` gives `com.android.test` modules a `qa`
build type that targets it, disables every other variant, and sets `android.experimental.self-instrumenting`, so the
test APK runs in its own process and reaches the minified app only through UiAutomator: no test class is ever loaded
into the R8 output (delivery review D-19, Android review M10). The test APK declares the app's package in `<queries>`.
Run: `./gradlew :qasmoke:pixel9Api36QaAndroidTest`.

### I-02 Notices 7.2 lists every artifact with its version, checked both ways (2026-10-10, WP-19)

`verifyLicences` keys 7.2 on Maven coordinates and compares the version and the licence too, so the notices always say
exactly what ships (154 artifacts at B1, all Apache-2.0 except DataStore's repackaged protocol buffers, BSD-3-Clause).
A version bump of a runtime library therefore changes 7.2 in the same merge; the check's failure gives the row to
paste. The 7.3 rows are matched by component name against `bundled.json`. `bundled.json` schema 1, as the check reads
it (WP-03 generates it):

```json
{
  "schema": 1,
  "components": [
    {"name": "Charis", "version": "7.000", "kind": "font", "licence": "OFL-1.1",
     "licenceFile": "charis-OFL.txt", "source": "https://…",
     "files": [{"name": "charis_regular.ttf", "sha256": "…"}]},
    {"name": "Lucide", "version": "1.51.0", "kind": "icons", "licence": "ISC AND MIT",
     "licenceFile": "lucide-LICENSE.txt", "source": "https://…", "count": 122}
  ]
}
```

The 7.3 table needs the columns Component, Version and Licence (others may follow, for example Kind, Files, Licence
file, Source). Until `bundled.json` exists, 7.3 must have no rows and `res/font/` no font file.

### I-01 The licence report is AboutLibraries 15.2.0, offline and strict (2026-10-10, WP-19)

Architecture 2.4 leaves the version to WP-19. 15.2.0 is the latest release on the Gradle Plugin Portal (2026-08-28;
Apache-2.0); it needs Gradle 8.8 or newer and works with AGP 9.4.1 and Gradle 9.8. Its Android plugin
(`com.mikepenz.aboutlibraries.plugin.android`) registers `prepareLibraryDefinitions<Variant>` for every variant and
adds the result to the variant's resources as `res/raw/aboutlibraries.json`. Configuration: `offlineMode`, no remote
licence or funding lookup, no platform (BOM) entries, `requireLicense`, `StrictMode.FAIL` with the allowlist of
architecture 20.6 (Apache-2.0, MIT, BSD-2-Clause, BSD-3-Clause, OFL-1.1); no "AndroidX licence identifier" was needed,
because the plugin maps every AndroidX POM licence to `Apache-2.0`. Verified: the configuration cache stores and
reuses its entry with the plugin applied (no fallback task was needed), and the build fails when a licence of the
classpath is removed from the allowlist. Known limit: in offline mode the report carries licence names and URLs, not
their texts (the plugin warns "does not contain the license text"); the Licences screen (WP-24) needs the texts, which
the plugin reads from a `configPath` directory of licence definitions, to be added with WP-24.
