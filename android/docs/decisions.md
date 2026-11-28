# PhonoTrainer for Android: integration decisions

Decisions the integrator (WP-19, then WP-26) takes where the planning documents leave a choice open, and the
measurements the work plan asks to record (NFR-02 with and without the Baseline Profile, NFR-03, the 16 KB alignment).
Newest first within each section. The planning documents stay authoritative; an entry here never changes behaviour
they fix.

## App shell

### I-43 The Watch coach marks float over the picture, anchored by each card type; the intonation badges wrap (2026-11-28, WP-17; follow-up of the accessibility sweep)

The Watch coach marks (spec F-01 item 4) were the captions' footer, inside their scrolling area. 5459f4c had put them
there because, under the captions and outside their area, the spotlight slip and the mark together left the phrase no
height on the managed device. While a short plays, the captions follow the word being said (design 9.4), so the mark
stayed below their fold. The accessibility sweep found "Got it" with empty bounds on the managed device: a touch could
not reach it without scrolling captions that scroll back at the next line. Measured with Robolectric native graphics in
a 412 × 760 dp window (the design phone under the shell's bars, Mix header), the captions' area is 126 dp tall at font
scale 1.0 and the mark 192 dp (295 dp at 2.0), so "Got it" was off screen at both scales.

The mark now floats over the picture (design 9.5 allows the one-time coach mark over a landscape picture), and each card
type anchors it from its own layout:
- Over a landscape picture, the drum or a poster, its foot sits on the picture's lower edge and its pointer points down
  at the words. On a card wider than tall (a phone on its side), it never goes below the card.
- Over a portrait video it stands on the caption slip and is as wide as the slip. Below font scale 1.3 it therefore ends
  84 dp from the edge, clear of the rail capsule; from 1.3 on, the rail is the action bar and the slip ends 8 dp from
  the edge. Its pointer points down at the slip's words.
- "Press and hold the picture to slow down" has no pointer.
- Where the mark is taller than its room (large text, a short card), it starts at the top of the card or picture and
  covers the start of the slip until "Got it".

The mark takes no room from the captions. It shows once the card's words are there, and never on a short that failed to
play, whose caution notice it would hide; the next short shows it. A touch on the mark's slip stops there: a tap on its
words would otherwise reach the picture and pause the short. Its margins take no touch, so the picture beside it still
plays, pauses and slows down. The captions' footer keeps only the volume notice, which holds no control.

`CoachMarkReachTest` (`:feature:watch`, native graphics) fails without each part:
- "Got it" off screen on the old footer;
- the mark over a portrait short's Replay when it was anchored at width / (16:9);
- no press and hold beside a mark whose guard took its margins;
- "Got it" under the card in an 830 × 400 dp window.

`ShortCardScreenTest.aFailedShortKeepsItsNoticeInViewAndLeavesTheCoachMarkForTheNextShort` fails without the
failed-short rule. `WatchAreaTest.eachCoachMarkIsInViewWhileTheShortPlaysAndGotItTakesATouch` touches all four marks on
the managed device and, after the first "Got it", checks that the short plays on past the picture's double-tap window.

The intonation badge that closes a phrase is a `FlowRow`. In one row, the uptalk's "What's this?" was laid out 0 dp wide
on the design phone at every font scale (native graphics). `IntonationChipLayoutTest` fails without it.

Design 9.4, 9.8 and the grafts table now say where the mark is. Open, for DESIGN:
- Renders `04` (its light, dark and grayscale files) and `06` still draw the earlier placements: `04` the hint line
  under the captions, `06` the hold tip high on the picture with an upward pointer. Design 9.23's "a 14 dp pointer
  toward its anchor" does not allow for the hold tip, whose mark has none.
- The placement of "Press and hold the picture to slow down" waits for DESIGN's confirmation. On a 412 dp landscape card
  at font scale 1.0 its slip covers 110 of the 232 dp picture, and the gesture still works above and beside it.

Open, not decided here: does the 48 × 48 dp rule of the screen audits (SC-12) measure a control's laid-out size or
Compose's touch bounds?
- `A11yAudit` (`problemOf`, and `Walk.look` for `assertCleanScrolling`), `WatchAudit`, `LearnAudit` and `LessonAudit`
  measure `touchBoundsInRoot`, which Compose grows to the 48 dp minimum touch target. So a control laid out 60 × 26 dp
  passes as 60 × 48. Only `assertCleanScrolling` reports a clickable node laid out at 0 dp (I-26), so the rail's More at
  60 × 0 passes `WatchAudit`.
- In a scratch run of `WatchAudit` measuring `boundsInRoot` instead, 8 of 132 Watch tests failed: the rail's Save (60 ×
  26) and More (60 × 0) in a 412 × 760 dp window at font scale 1.0, the slip's change chip (103 × 32), the picker rows
  (about 30 × 32), the More sheet's segmented options (42 dp, the shared `SegmentedControl` defect) and the clip title
  (32 × 48, a legacy-graphics artefact).
- The chips rely on Compose's touch-target expansion by design. So the choice is between accepting the expansion where
  no neighbour competes for the area and requiring 48 dp layouts.
- The coach tests and `WatchRobot.touchGotIt` already use clipped layout bounds for "Got it".

### I-42 A notice takes the height its content lays out, a sheet draws its own handle with the focus ring, and the Clip page's tabs keep their row (2026-11-28, WP-03, WP-15, WP-16; round 2's follow-ups)

`Notice` fixed its row at its content's minimum intrinsic height (`height(IntrinsicSize.Min)`) so a caution's 3 dp bar
could fill it. This is the pattern I-30 removed from `PaperCard`, and an action that wraps lost its last lines the same
way: at font scale 2.0, a `FlowRow` of chips in a notice's action left "Lexical contraction · 6" at 0 × 0 dp. The notice
now takes the height its content measures, and the caution bar is drawn along it at the start (`drawBehind`, RTL-aware)
with a 3 dp start padding. The preview goldens are unchanged. A plain `FlowRow` is now safe in a notice's action as
well, which replaces I-30's sentence that it is not. `NoticeLayoutTest` (`:core:designsystem`) fails without the change.

Material 3 1.4.0 wraps a modal sheet's drag handle slot in a clickable box of its own (`DragHandleWithTooltip`), and
that box takes the keyboard focus. So `PhonoSheet`'s labelled handle (I-30) was a focus stop that drew no ring (A-13),
inside a node no test tag reached. `PhonoSheet` now passes `dragHandle = null` and draws its own handle control at the
top of the sheet. It has the app's focus ring, the tag `ui.sheet.handle`, the label "Drag handle" and a button role. Its
behaviour is Material's, driven by the sheet's state: a tap opens a half-open sheet whole and dismisses an open one, and
TalkBack offers Dismiss and Expand or Collapse, with Material's words. Dragging works anywhere on the sheet, as before.
The ring takes 2 dp around the 48 dp target, so sheet content starts 4 dp lower than with I-30's handle, and Material's
long-press tooltip on the handle is gone. `PhonoSheetA11yTest` (`:core:ui`) fails without the change.

On the managed device, with a sheet keyboard test the lane ran but did not commit, Tab reached the handle of the IPA
chart's symbol sheet, and the focus colour showed on 504 of 504 edge positions around it. Two things differ from a
page's walk. First, the activity's window keeps its own focused node while the sheet's window has the keys. Second,
Compose's `captureToImage` of a node in the sheet captures the activity's window, because a modal sheet carries no
dialog semantics. `PixelCopy` of the sheet's window answers `ERROR_SOURCE_NO_DATA` on the emulator; drawing the sheet's
root view in software works.

A Home shelf card's menu offers "Watch" only for a clip the computer still has (CR-FOLLOWUP-LIB-4, I-31), as its
TalkBack actions and the Library row already did. `ClipTranscriptTab.onOpenShort` is null for a clip deleted on the
computer, so WP-31's transcript draws its phrase times as text, not as controls that do nothing (CR-UI2-1, applied by
the integrator in 11b4f12).

The Clip page's tab row: measured with native graphics, 43644fc's focus ring made the row 55 dp instead of 49 dp at font
scale 1.0, and moved the words 3 dp down. At font scale 2.0 it was 66 dp before and after. The ring took 2 dp on each
side of a 48 dp box, and the bar left the tab. A tab is again one selectable column of its words and its 3 dp bar, and
its ring is drawn 2 dp around it without taking room. The row is 49 dp again, and each tab is at least 48 dp.
`ClipTabsLayoutTest` (`:feature:library`) fails on 43644fc's row.

`LibraryDeletionTest` counts every hello of the test against the computer's 20 a minute, not only the wait's: the
computer's clock is frozen (I-05), so the seeding's and the pairing's hellos fall in the same minute. The whole test
sends 4 hellos on the managed device (3 with an identity proof).

Device runs on wp/FOLLOWUP-UI-2 before its merge (2026-11-28, pixel9Api36): e2e.home 5/5, e2e.library 11/11, e2e.a11y
52/52 (UnpairedSweepTest 30/30 with the Mix sheet), e2e.learn 6/6, e2e.settings 8/8, e2e.watch 9/9, e2e.lesson 9/9. On
the merged tree e2e.watch has 10 tests (I-43 added one).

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
plain `FlowRow` is now safe in a card, and `IntrinsicFlowRow` keeps working. `Notice` kept the same pattern for its
caution bar until I-42 (2026-11-28) changed it the same way, so a `FlowRow` in a notice's action is now safe too.
`CardLayoutTest` (`:core:designsystem`) and `HomeChangesLayoutTest` (`:feature:home`) fail without the change.

CR-A11Y-1: Material 3 1.4.0 makes a modal sheet's drag handle a control (a click that expands or dismisses the sheet,
plus Dismiss, Expand and Collapse). `PhonoSheet` filled it with the wordless `SheetHandle` (32 × 24 dp). `PhonoSheet`'s
handle now sits in a 48 × 48 dp box with Material's own label, "Drag handle" (`ui_sheet_handle`), which Material merges
into its control. Material's default handle is also 48 dp tall (22 dp around a 4 dp bar), so sheet content starts 24 dp
lower. `SheetHandle` stays decorative for the share sheet. `PhonoSheetA11yTest` (`:core:ui`) fails without the change.
I-42 (2026-11-28) replaces this handle: Material's own handle box took the keyboard focus and drew no ring, so
`PhonoSheet` now draws its own handle control with the focus ring, the tag `ui.sheet.handle` and the same label.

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

### I-44 Pairing again with a forgotten computer gives it its clips back (2026-11-28, WP-08; CR-SYNC-LISTING)

Spec 7.4 says re-pairing with the same computer (same server id) keeps everything. Architecture 7.3 had a listing never
touch a `FORGOTTEN_COMPUTER` clip again. So after "Forget this computer" and pairing again with that computer, its clips
kept "From a computer you forgot", were never updated by its listings, and were never removed when it deleted them
(`ForgetRepairFlowTest` asserted that). The product rule: the clips of the server id this phone pairs with again are
that computer's clips again (`ACTIVE`, listed, deletable from there); clips of another computer stay forgotten. A clip
row keeps the server id it came from (`clip.server_id`), so no schema change was needed.

`CatalogueReconciler` now gives the clips back at the paired computer's first listing (`ClipDao.restoreForgotten`,
before the library tag), as if the computer had never been forgotten. An earlier library's clips become
`OTHER_LIBRARY`, with the library notice. A clip deleted on the computer meanwhile goes after two complete listings,
mass-deletion guard included. Nothing already on the phone is downloaded again.

A listing must not give the clips back to a computer forgotten while it was on its way. `forget()` clears the pairing
before `ForgetCleanup` tags the clips, so the reconcile reads the pairing again inside its own transaction. It ignores a
listing whose computer is no longer paired (`ListingOutcome.NoLongerPaired`; the pass ends `NotPaired`), and the
listing's record moved into that transaction. Before this, such a late listing also added the forgotten computer's new
jobs as `ACTIVE` clips and recorded its time. The check stays correct once v1-complete runs `forget()` inside
`SyncController.exclusive` (architecture 6.3).

Tests: `CatalogueTest` (the restore, the earlier library, another computer's clips, the late listing) and `ClipDaoTest`.
On the device, `ForgetRepairFlowTest` (the Library tags both clips forgotten after the forget, and neither after
pairing again) passed. Spec 7.4 and QT-18 (v1-complete) and architecture 6.3, 7.3 and 8.8 now say this: with the same
computer a forgotten clip is that computer's clip again, offered for deletion as any; with another computer it stays
"From a computer you forgot".

### I-41 An upload's foreground start is part of the upload, and a lost re-run answer counts only on the job it re-ran (2026-11-28, WP-09; round-2 review of FOLLOWUP-TRANSFERS)

Three queue defects found by the round-2 review. Each has a regression test that fails on the previous code.
- Since round 2, the uploader announces each file as its upload starts (`UploadForeground.starting`), and WorkManager's
  `setForeground` suspends there. That call ran after `Pick` had marked the row SENDING, before the upload was
  registered in `ActiveUploads`, and outside the block that puts a stopped upload back to waiting. So a stopped worker
  left the request SENDING with nothing sending. "Stop sending" and "Remove" tapped there stopped nothing, and the held
  file was sent anyway. Fix: `starting` is now the first step of the registered upload (`Uploader.upload`'s `async`).
  Tests (`UploaderTest`): `aWorkerStoppedWhileItsFileEntersTheForegroundLeavesTheFileWaiting`,
  `stopSendingWhileTheFileEntersTheForegroundHoldsItAndNothingIsSent`.
- `QueueReconciler`'s lost-answer path took any RERUN operation found by the job's `client_request_id`, whatever had
  happened since. Take a request re-run twice. A late report of the job that the second re-run replaced moved the
  request back to it and applied that job's failure, with a notification. That job's `deleted` event then ended the
  request while the newest job ran. Fix: a report counts as a lost re-run answer only while the request is still on the
  job that operation re-ran (`op.job_id == request.job_id`; architecture 8.6). Tests (`QueueFlowsTest`):
  `aLateReportOfAJobTwoReRunsAgoNeitherTakesTheRequestBackNorEndsIt`;
  `aReRunWhoseAnswerWasLostIsFoundInTheListingByItsKey` keeps the real lost-answer path working.
- This is I-24's QT-8 defect on the upload path. A file refused for the whole queue (`credential_rejected`,
  `phone_access_off`, `app_too_old`, `lan_forbidden`, or the client's own blocking errors such as a different computer:
  `Outcome.Blocking`) stopped the upload run with no probe. While the job channel was open, the status stayed
  "Connected". Fix: the uploader now runs `ComputerStatusRepository.checkNow()` there, the same way
  `SyncOrchestrator.sendBlocked` does (architecture 8.5). `no_space` pauses uploads only and does not probe. Test
  (`UploaderTest`): `aFileRefusedForTheWholeQueueWaitsAndTheProbeSaysWhy`; QT-8's third end-to-end test (I-24) fails
  without it.

### I-34 "Last synced" compares server ids, which the sync engine now names (2026-11-27, WP-07 follow-up; 2026-11-28, CR-SYNC-LISTING)

`PairedComputer.lastSync` (F-21, F-22) counts the sync engine's last complete listing (`SyncController.lastSynced`,
CR-WP08-1) only when it is not older than the pairing. So a pass still running for a computer the learner forgot can end
after the next pairing and read as the new computer's "Last synced", and "Connect again" with the same computer hides
its valid time until the next listing. `sync_meta` records the computer each listing came from (`listing_server_id`,
written with the time), but `SyncController` gives only the time.

The rule is in place in `:core:connectivity` (`DefaultComputerStatusRepository`), which reads listings as
`LastListing(serverId, at)`: a listing that names its computer counts when it is the paired computer's, however old, and
never when it is another computer's, however recent; one that names none counts only from the pairing on, as before.
`LastSyncTest` covers both rules; its server-id test fails with the time rule alone.

Since CR-SYNC-LISTING (2026-11-28; FOLLOWUP-CONN-TOOLING's change requests 3 to 6), the server ids arrive:
- `SyncedListing` and `SyncController.lastListing` (`:core:domain`, additive with a default body);
- `SyncMeta.observeLastListing`, over one write of the listing's server id, library id and time (`SyncMetaDao.putAll`)
  and one query (`observeMany`);
- the fake's `lastListingFlow` (`:core:testing-jvm`);
- `listings()`, read from `lastListing` with `lastSynced` as the fallback (WP-07).

`LastSyncTest`'s harness tests (forget A, pair B, A's late listing gives no time; "Connect again" with A keeps A's
earlier time) fail with the time-only source. The library id is not compared: "Last synced" is the computer's (F-21),
and a listing of the paired computer from a new library is still its last sync. Architecture 3.4 says this now.

### I-31 A clip deleted on the computer offers nothing that leads to the feed, on its rows too (2026-11-27, WP-16; CR-FOLLOWUP-LIB-1, CR-A11Y-2; 2026-11-28, CR-FOLLOWUP-LIB-4, CR-UI2-1)

`ClipSummary.deletedOnComputer` (CR-FOLLOWUP-LIB-1, `:core:domain`, additive), which `ClipMapping.summary` fills
(CR-FOLLOWUP-LIB-2, WP-08), lets the Library row's menu offer only "Open clip page" for a clip the computer deleted
while another screen holds it. `ClipRow` and `ClipCard` drop their "Watch" TalkBack action for it. The Clip page's
Transcript slot first got a phrase opener that did nothing; since CR-UI2-1 (2026-11-28) it gets none
(`ClipTranscriptTab.onOpenShort` is null), as the page's Shorts and change rows get none, so WP-31's transcript draws
its phrase times as text. Home's shelf card loses that TalkBack action with `ClipCard`, and since WP-15's
CR-FOLLOWUP-LIB-4, merged through FOLLOWUP-UI-2 (2026-11-28, I-42), its menu offers only "Open clip page" for such a
clip too. The corpus never indexes such a clip (`ClipDao.needingIndex`), so one rule,
`ClipRules.nothingStored`, decides both the "On this phone" block's "Nothing of this clip is on this phone." and the
Shorts tab's note. Otherwise the tab says "This clip's shorts aren't on this phone.". Product-spec F-05 States records
the behaviour.

CR-A11Y-2: `ClipCard` and `ClipRow`'s open target, the Clip page's tabs, its Shorts rows and its change rows draw
`Modifier.focusRing`. Proof: one Robolectric test per control (each fails without its ring), and on 2026-11-27
wp/WP-19-a11y's `KeyboardTraversalTest`, with `KnownDefects.drawsNoFocusRing` returning false, passed 4/4 on
`pixel9Api36` (Home, Clip page, Settings, Shift+Tab and D-pad). That exemption has since been removed (I-26).

`LibraryDeletionTest` waits as `TestSeeder` does (I-23): it never releases the periodic sync, and it asks for the next
sync pass only after the computer has answered the last pass's listing. It asserted that the wait said hello fewer than
20 times; since 2026-11-28 every hello of the test counts against that limit (I-42).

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

### I-39 The Baseline Profile is recorded on `nonMinifiedQa` against the host-side fake computer, drawing and animating (2026-11-28, WP-19)

`:baselineprofile` (architecture 21.6) applies `phonotrainer.android.baselineprofile`, a twelfth convention plugin
(architecture 2.3 lists it now). It applies `phonotrainer.android.test` and the producer side of
`androidx.baselineprofile` 1.5.0, and sets up the host-side fake computer of I-36 with build-logic's `useHostComputer`,
as `phonotrainer.android.test.hostcomputer` does; `phonotrainer.android.application` applies the consumer side to
`:app`.

Build types:
- The plugin derives `nonMinified<X>` and `benchmark<X>` from every build type that is not debuggable. Only the two
  derived from `qa` stay, in both modules (`BaselineProfileBuildTypes`); those derived from `release` would record and
  measure the same code a second time.
- `nonMinifiedQa` records the profile with the classes' real names, which R8 rewrites for the minified builds.
  `benchmarkQa` (R8 and resource shrinking as `qa`, profileable, debug key) runs the benchmarks.
- Each variant gets its own test package (`generator`, `benchmark`) as an instrumentation argument. Without it, the
  plugin's rule filter skips the other variant's tests through an assumption, and the managed device reports those skips
  as failures.
- The consumer merges into `app/src/main/generated/baselineProfiles/` (`mergeIntoMain`), so release and `qa` compile the
  one committed file. Only `qa` has a producer, and no ordinary build generates it
  (`automaticGenerationDuringBuild = false`). No start-up profile is recorded, so R8's DEX layout optimization stays
  off.
- Nothing in `check`, `lintDebug`, `assembleDebug` or `assembleRelease` compiles the module (it has neither variant), so
  `make android-check` and CI's build job also run `:baselineprofile:assembleNonMinifiedQa` and
  `:baselineprofile:assembleBenchmarkQa`.

The journeys (`Journeys.kt`): the first launch (Welcome, Connect with the address typed and a pairing code, the first
sync); cold start to Home with twenty clips, until the shelf shows their cards; Today's set, with the first short's
lesson opened until it shows its word and closed; one change across the clips, opened from that short's slip as a
learner opens it (the change chip, its page in Learn, "Watch examples"), and twenty swipes there; Home again, from its
tab. The swipes run in the change, not in Today's set: Home makes the day's set as soon as one clip is on the phone
(F-08-AC3), so during the first sync the set held a single short in one run and four in another, while the change has
one short in each of the twenty identical clips, the same every run, and no questions. The mode picker's sheet has no
resource ids, so the journeys reach the change through Learn.

The fake computer is I-36's, from the same build logic (one build service per module): the device test tasks start
`scripts/device-qa/host_computer.py` as soon as they read the harness's address, while the emulator boots, with
`HostComputerSetup.BASELINE_PROFILE`: after "ready", nineteen copies of the seeded clip's media go to its web API
(`POST /api/jobs`, analyses of 0.2 s), and the first `computer` answer waits until `status` counts twenty clips done.
Round 2's wrapper around the Gradle command (`baselineprofile/with_fake_computer.py`) did the same from Python; it is
gone, so one harness serves both modules. Every command drops the fake computer's lines already followed before it
writes (a pairing code that came after its caller stopped waiting is never handed out), closing the harness ends a start
still running at once, and the tests' answer timeout is the instrumentation argument `hostComputerTimeoutMs`: the
setup's longest start (ready 180 s, the extra clips 300 s, the command 30 s) plus 60 s, 570 s here and 270 s for
`:qasmoke`. The tests wait in the Library, filtered to "On this phone", until all twenty clips are there.

Every wait is for an effect the test can see (on screen, or in the device log), never a fixed delay:
- The start-up benchmark waits for Home's report in the device log before it looks at Home: ActivityTaskManager's "Fully
  drawn com.mapineda48.phonotrainer/…" line, with the main and system buffers cleared in the setup. So none of the
  test's gestures or screen reads falls inside the time to full display. It then scrolls to the shelf's cards, the
  visible effect. `StartupBenchmark` reports the test's scroll gestures and those that began before the report
  (`waitScrollCount`, `waitScrollBeforeFullDisplayCount`, `waitScrollBeforeFullDisplayMs`; I-40 says why).
- Elsewhere, the wait for Home's cards stands still while Home loads (`Screen.awaitInside`). The shelf's block is there
  from Home's first frame: a `scrollTo` brings it on screen when it is not, and one slow scroll puts it a tenth of the
  way down the page, where Home's scroll anchoring keeps it. The page is then only read until the cards' row appears.
- The feed's measure block ends when the tenth swipe settles. A black box cannot see a short's sound: the short's
  progress bar read 0.0 through accessibility while it played. `SwipeToSoundMetric` therefore reads the swipe sections
  with SQL, open ones included, and counts the last one still open at the trace's end apart
  (`swipesUnheardAtTraceEndCount`). `TraceProcessor.Session.querySlices` drops every slice that has not ended, so the
  first version's `swipesWithoutSoundCount` (round 3, 344633e) was 0 by construction.
- A tap waits for its target to stand still (the same bounds on two reads in a row). With animations on, a chip found
  while the slip changed its form was tapped where it no longer was.
- Coach marks are read once the current short's captions show (a mark comes in the same state), and a mark counts as
  dismissed when its words gave way on two reads in a row.
- A swipe the emulator dropped (the position unchanged 5 s later) is made again, up to twice (three swipes in all),
  unless the position changed in the meantime. A feed that still moved twice is brought back from the set's questions
  before its position is read.

The managed device is set up as a phone draws and animates:
- The ATD image turns HWUI's drawing off (`debug.hwui.drawing_enabled`). Start-up then skipped its drawing cost (TTID
  650 ms with the profile, against 773 ms drawing), and `dumpsys gfxinfo` counted no frame. The journeys set it to 1 and
  restart the app.
- `testOptions.animationsDisabled` has `am instrument --no-window-animation` set the window, transition and animator
  scales to 0 (AOSP `Instrument.java` sets indices 0, 1 and 2). Compose's animations, the feed's snap and the lesson
  sheet's slide among them, then end in one frame. `phonotrainer.android.baselineprofile` turns the setting off for this
  module only, and a scale found at 0 is set to 1.
- SurfaceFlinger records no frame timeline on this emulator ("Observed no expect/actual slices"), so the feed reads
  `dumpsys gfxinfo` (`FrameTimingGfxInfoMetric`).

What the emulator taught:
- On API 34 and later without a root adb session, Macrobenchmark resets compilation by uninstalling and reinstalling the
  app, which clears its data. So the library is made inside the measured scope whenever the package's install times
  changed (`StudyLibrary.afterInstall`).
- On Windows, the profile file's default name made its path under a worktree's
  `build/outputs/managed_device_android_test_additional_output/` pass the 260-character limit. adb's pull failed ("Not a
  directory") and the plugin reported no rules, so the generator writes `app-baseline-prof-<time>.txt`.

The trace marks' names are copied in `:baselineprofile`'s `FeedTraceNames`: a black box has no compile link to
`:core:player`'s `FeedTrace`. So an iteration whose trace has no `PhonoSwipeToSound` section or no `PhonoCaptionLagMs`
value fails, rather than reading as no swipe without sound and a lag of 0. The swipe sections' cookies are numbered
across the process (one counter for every pool's tracer), since the trace pairs an async section's end with its
beginning by name and cookie.

The hygiene check reads the generated profile as what it is (WP-06): its mangled Kotlin names are no long tokens, and
the package path in a JVM descriptor (`HSPLcom/<handle>/…`, `(Lcom/<handle>/…`, `;JLcom/<handle>/…`) is one of the
public handle's allowed forms; every other rule still applies there.

The committed profile (45,971 rules, e8d95bb) was recorded on 2026-11-28 on the lane's tree with the round-2 baseline
17b9b1a merged in, with the documented command and no class filter, drawing and animating, in 21 min 8 s. The `qa` APK
of that tree carries it as `assets/dexopt/baseline.prof` (14,589 B; 14,618 B in the `benchmarkQa` APK that I-40
measured). On the lane, the app's code then changed only in `FeedTracer`'s cookie counter and in comments, and the
journeys only in their waits, so it was not recorded again there. The other round-3 lanes, merged before this one
(0f73d44), changed code on the journeys' path (the Watch coach marks, I-43; the sheets' drag handle and Home's shelf
menu, I-42; the sync engine's listing, I-44). Open: the profile has not been recorded on the merged tree; the integrator
records it again when the start-up path changes (AGENTS.md section 4).

To record it again, under the GMD lock from `android/`:
`python scripts/device-qa/gmd_lock.py -- ./gradlew :app:generateBaselineProfile`. To measure: the same with
`:baselineprofile:allDevicesBenchmarkQaAndroidTest` (one benchmark with
`-Pandroid.testInstrumentationRunnerArguments.class=…`).

### I-38 Every end-to-end test starts with notifications never allowed (2026-11-28, WP-19)

The system, not the app's process, keeps a runtime permission, so a grant of Android 13's `POST_NOTIFICATIONS` outlived
the test that made it. The queue's `F23ReadyNotificationTest`, `Qt05ComputerRestartTest` and `Qt12RestartWithALineTest`
(`QueueRobot.allowNotifications`) and the smoke's `NotificationSummaryTest` and `NotificationTapTest` allow
notifications so they can see real ones. Every later class of the same instrumentation process then found them allowed,
so whether the F-23 question was asked depended on the order of the classes. In the integrator's whole `:app` run of the
round-2b baseline, `e2e.share`, which runs after `e2e.queue`, failed four tests that pass when the area runs alone (21
of 21). `ShareAutoCloseTest`'s three failed through its assumption, which the managed device reports as a failure
(I-25). In `ShareFilesTest.twoVideosAndAnAmrAddTwoRequestsAndNameTheThird`, with no question to hold it, the sheet
closed by itself 2 s after storing, before the robot's 3 s wait for the question ended. `UnpairedSweepTest`'s two
question audits would have skipped the same way after a grant.

- `PerTestIsolation.testStarted` takes such a grant back before every test (`e2e/support/TestNotifications.takeBack`).
  It calls `PermissionManager.revokePostNotificationPermissionWithoutKillForTest(packageName, userId)` by reflection,
  under the shell's `REVOKE_POST_NOTIFICATIONS_WITHOUT_KILL` and `REVOKE_RUNTIME_PERMISSIONS`. That method is a test API
  of Android 13 and later, written for an instrumentation in the app's own process; CTS's `LightBarTests` calls it the
  same way. The public revoke (`UiAutomation.revokeRuntimePermission`, `pm revoke`) ends the app's process, which runs
  the tests.
- A failure is recorded, never thrown, because a `RunListener` that throws leaves the run (I-25). The tests that need
  notifications never allowed check it with `TestNotifications.assertNeverAllowed`, which names the failure.
  `ShareAutoCloseTest` and `UnpairedSweepTest`'s two question audits now fail, saying why, instead of skipping.
- `NotificationIsolationTest` (`e2e.smoke`, in name order) proves it. One test allows notifications. The next, in the
  same process, starts with them never allowed, `Notifier.permissionState` NOT_ASKED and the question offered. Without
  the take-back the second test fails.
- `ShareRobot.awaitPastTheQuestion` reads what the sheet says while it shows: it waits for the words and answers the
  question "Not now" only if it comes. `ShareFilesTest.onAPhoneAlreadyAskedTheSheetSaysWhatItAddedAndClosesByItself`
  covers the sheet with no question; with the old 3 s wait it fails, because the sheet is already gone.
- Not taken:
  - A per-class fake `NotificationPermissionAsker` (`@UninstallModules(NotificationsModule)` plus `@BindValue`) keeps
    the in-app question but cannot open the system's dialog once the permission is granted: the request returns at once.
    So `theSystemDialogHoldsTheSheetUntilItIsAnswered` would still depend on order.
  - The queue's tests cannot see their notifications without the grant, because Android 13 drops a post from an app that
    lacks it.
  - Fixing the class order would hide the dependence, not remove it.
- Proof (2026-11-28, API 36 managed device, gpu=host): the whole `:app` suite with no filter passed 201 of 201, none
  skipped, in 14 min 26 s, with the queue's three granting classes running before `e2e.share` in the same process.
  `e2e.share` alone passed 22 of 22.

### I-37 The release build's own checks: no tracking SDK, 40 MB, 16 KB pages, and version N and N+1 (2026-11-27, WP-19)

Work-plan WP-19 asks for X-AC1's dependency half, NFR-03 with `apkanalyzer`, the 16 KB alignment check and version N and
N+1 for the update test (X-AC7). `android/scripts/` is WP-06's in v1-core, so all of it is build logic
(`build-logic/.../release/`), applied by `phonotrainer.android.application` and `phonotrainer.android.test`:
- **`verifyReleaseDependencies`**, part of `check`, walks the resolved graph of `releaseRuntimeClasspath` and fails on a
  denylist of analytics, crash-reporting, advertising, telemetry-export and cloud groups (`TrackingSdkDenylist`). A
  group covers its subgroups; Play services and OpenTelemetry are narrowed to their measuring, advertising, messaging
  and exporter modules. Play services' legacy messaging (`play-services-gcm`, `-iid`), its logging and experiment
  telemetry (`-clearcut`, `-phenotype`) and Google's API clients (`com.google.api-client`, `com.google.apis`) are denied
  too (67 entries). The failure names the chain of modules that brought each one in. A part of the classpath that does
  not resolve fails the task too, naming what was not checked, so a pass means the whole graph was walked. It is a
  denylist, not an allowlist: 7.2 already lists every artifact both ways (I-02), and most tracking SDKs carry an
  allowlisted licence (Firebase Apache-2.0, Sentry MIT), so the licence check alone would let them through. On the tree
  it checks 173 external modules and passes. Proved by a ProjectBuilder test (a transitive `firebase-analytics` behind a
  harmless library fails it, with the chain) and once on the real app with `io.sentry:sentry:8.0.0` planted by an init
  script.
- **`verifyLicences`'s planted faults** run on copies of the real tree (`VerifyLicencesRealTreeTest`: the repository's
  notices, `:core:designsystem`'s licence texts and fonts, and a report made from the real 7.2). The task passes on them
  as they are, and each of the six faults of WP-19's proof makes it fail. The real `:app:verifyLicences` was also seen
  failing with `lucide-LICENSE.txt` removed. The faults on bundled components are planted on what the copied
  `bundled.json` names (a font family's file and its SHA-256, a licence file, the component's 7.3 row), and the 7.2
  faults on the copied 7.2 table, so a consistent font change of WP-03 leaves the test valid.
- **`verifyReleaseApk`** finalizes `assembleRelease`, so every gate that assembles the release APK checks it with no new
  command: definition of done item 3, `make android-check`, CI's build job, the merges. It stays out of `check` because
  it needs the R8 build. It reads `apkanalyzer apk file-size` and `download-size` and fails above NFR-03's 40 MB, read
  as 40,000,000 bytes (the stricter, decimal reading) and applied to both sizes: the task fails when either
  apkanalyzer's file size or its download size is above it (the file size, the larger, is the binding one). It runs
  `zipalign -c -P 16 -v 4` from the build tools the Android plugin uses (36.0.0; otherwise the newest installed, never
  older than 35.0.0, as an older zipalign has no -P option; with none, the task says to install build tools 35.0.0 or
  newer). It also reads every 64-bit native library's `PT_LOAD` segments, the ELF half of 16 KB page support that
  zipalign does not see; 32-bit libraries are listed, not judged. It needs the SDK Command-line Tools and build tools
  35.0.0 or newer.
- **Measured** on the unsigned R8 release APK of 63b62aa's app code: **9,249,240 bytes (9.25 MB) file, 5,236,164 bytes
  (5.24 MB) download**, 23 % of the limit. `zipalign -c -P 16 -v 4`: **verification successful**. Eight native libraries
  (`libandroidx.graphics.path.so` and `libdatastore_shared_counter.so` for arm64-v8a, armeabi-v7a, x86 and x86_64) are
  all stored uncompressed at 16 KB boundaries, with every loadable segment aligned to 16,384 bytes (the 32-bit ones
  too). Planted: a 5 MB limit fails on both sizes, and the same APK repacked without alignment fails zipalign (12
  entries BAD, the eight libraries among them). Round 3 (wp/FOLLOWUP-QA-TOOLING on 17b9b1a): 9,266,844 bytes (9.27 MB)
  file, 5,237,675 bytes (5.24 MB) download, zipalign 36.0.0 verification successful.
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
- `phones` writes `status` and answers its second line, the paired phones that are not revoked (`host_computer.py`,
  WP-06). The harness reads both lines of every `status`, so neither is left for the next command. A phone that forgets
  the computer revokes itself (`DELETE /api/phone/devices/self`), so `UploadCancelRerunDeleteSmokeTest` reads the count
  once paired and waits, after "Forget this computer…", for it to drop by one. Earlier tests' phones stay paired there,
  so the check is relative.

The code goes only through the pipes and the socket, never to a file, an argument or the build's log. The fake
computer's throwaway path is hidden from every log line, as printed, as Python's repr prints it and with forward
slashes. Other paths of the computer, such as the repository's in a traceback, can still appear. Analyses take 30 s, so
a test can cancel a running upload; a cancel lands within one of the nine steps, about 3 s.

The service closes when the build ends, whatever its outcome: `quit` on its input, and the fake computer deletes its
throwaway directory. If it is still running 30 s later it is killed with its child process, and the directory may stay.
If the Gradle daemon dies and the service is never closed, its end of the fake computer's input pipe closes, and
`host_computer.py` stops by itself and deletes its directory. It stops at the end of a terminal or pipe input; a file
or the null device as input is read to its end and it keeps serving. One failed connection is logged and does not stop
the harness.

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
  computer connected"; the computer's paired phones one fewer.

Round 3: 5/5 on the API 36 managed device in 3 min 23 s (job counts 3, 4, 4, 3; paired phones 4, then 3 after the
forget; no fake computer process or throwaway directory left).

Test details:
- Dialogs are separate windows whose test tags are not exposed, so a dialog's button is found inside it by a text only
  the dialog shows.
- The app's strings are read by resource name; the `qa` shrinker keeps the names (checked with `aapt2 dump resources`).
- `POST_NOTIFICATIONS` is granted after `pm clear`.
- A milestone's spoken label is looked for among its node's words.

No keep rule was missing. Serialization, Hilt and its workers, Room, WorkManager's sync, download and queue work (send,
cancel, re-run, delete), Media3 and the forget all ran minified.

Not proven:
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

Follow-up (2026-11-28, WP-07): a tick of a timer replaced before it ran out no longer re-arms the timer that replaced it
(`ProbeMachine`: only the tick armed for the current deadline re-arms), so a stale tick cannot restart that wait from a
clock that is behind. `e2e.connect.StatusReProbeTest` is the end-to-end regression test of the original symptom: seeded
library, app closed, `Unreachable`, `checkNow`, then `NotReachable` within 20 s with the test clock unmoved, then Home's
card. With the tick on the wall clock alone it fails ("the status went Connected -> Checking"). `LibraryLastSyncTest`
now waits for `NotReachable` rather than anything but `Connected`.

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
  It has its own tests; every test starts with notifications never allowed (I-38), and they fail, saying why, when it
  does not. The other tests answer it in the settings before the app starts, so it never covers their states. A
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

`gmd_lock.py` now does this itself (WP-06, CR-A11Y-4). Before each run, while it holds the GMD lock, it reads the count
in the AVD home the plugin uses: `ANDROID_AVD_HOME`, `ANDROID_USER_HOME/avd`, or `.android/avd` under
`ANDROID_PREFS_ROOT`, `ANDROID_SDK_HOME` or the home (`USERPROFILE` on Windows, `HOME` elsewhere). When the count is
above 0 and no `qemu-system*` or `emulator` process runs (`tasklist`, `ps`), it writes 0 in the plugin's own format and
says so on standard error. When the plugin's `active_gradle_devices.lock` exists, it does this under that lock, if it
can take it within 5 s. It changes nothing while an emulator runs, when the process list cannot be read, or while the
plugin holds its lock. A run outside the GMD lock, between counting its device and starting its emulator, could lose its
count; every copy on this computer runs under the lock.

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
`Range`, statuses, signatures). `FakeComputer` needed no new fault (round 3 added two knobs, `nextJobIdEndings` and
`revokeDeviceOn`, for QT-12 and QT-8 below). QT-1 and QT-13 stay with the [emulator] kit (`torture.py`); QT-4's Wi-Fi
drop is the scripted network plus `stallUpload` and `TestTime` (I-05).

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
  once. Ids made within one second differ only in their random ending, so QT-12's id order came from the fake
  computer's seeded random stream: the same in every run, but not chosen. QT-12 now pins them with
  `FakeComputer.nextJobIdEndings("ccc3", "bbb2", "aaa1")` (WP-05a), so the snapshot's order is the reverse of
  acceptance by construction. With `onJob`'s early return removed it fails on the re-run order ([aaa1, bbb2, ccc3]
  where [ccc3, bbb2, aaa1] is expected; round 3);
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

Round 3 found QT-8's gap on the upload path too: a file whose upload was refused with `credential_rejected` went back
to waiting with no probe, so Requests showed the file waiting without "Connect again" while the job channel lived
(`Uploader`, WP-09; QT-8's third test). That test uses `FakeComputer.revokeDeviceOn("/api/phone/uploads", "POST")`
(WP-05a), so that the upload's declaration, coming after the pass's listing, is the first call to meet the revocation.
Without transfers-2's `Uploader` fix (c159453, merged in 16672b7; I-41), on FOLLOWUP-QA-TOOLING's branch, it fails
(still "Connected" 45 s after the 401); with the fix the class passes 3/3.

Run times of `e2e.queue` (15 tests, managed device `pixel9Api36`, aosp-atd API 36 on WHPX on the Windows development
computer, two other lanes building), with the queue lane's candidate fixes applied: three runs of the final suite, 15 of
15 each, the Gradle task taking 1 min 57 s, 1 min 52 s and 1 min 53 s (92 s, 93 s and 93 s in the tests). Before the
recordings waited to catch up, one run in three found QT-9's read race above, and before QT-8's send path drained its
passes, one run in three found its race. Without the fixes, the suite takes 4 min 23 s and 11 of 15 pass. With the
merged WP-08 and WP-09 fixes, an earlier copy of the suite (ed1af9a) passed 14 of 15 on FOLLOWUP-TRANSFERS' branch, all
but QT-10; `Qt10DeletedWhileOpenTest` failed before WP-17's fix and passed after it. Round 3 added QT-8's third test, so
the suite has 16 tests (15 of 16 on FOLLOWUP-QA-TOOLING's branch, without the `Uploader` fix, above).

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

## Measurements

### I-40 NFR-02, SC-08 and SC-09 on the emulator, without and with the Baseline Profile (2026-11-28, WP-19)

The setup:
- Device: the managed device `pixel9Api36`, Android 16 (API 36) `aosp-atd` x86_64, under WHPX with `gpu=host` on the
  8-core Windows development computer. HWUI drawing is on and the animation scales are at 1 (I-39). CPU clocks are not
  locked.
- Each run started at a quiet moment, held the GMD lock, and sampled the host's CPU load every 30 s. A quiet moment
  means the load stayed under 25 % for 30 s. The feed run stayed at or under 17 %. The start-up runs had one sample each
  over 25 %: 29 % while their own build ran, and 37 % once during the comparison run. The lesson runs' own builds
  reached 58 % (the first run) and 57 % (the second) before their benchmarks started, and the second run reached 26 % at
  06:49–06:50. In the first, another build reached 94 % from 04:19 to 04:21, during its first two iterations without the
  profile.
- Build: `benchmarkQa` (R8 as `qa`), with the profile committed on the same branch (45,971 rules;
  `assets/dexopt/baseline.prof` 14,618 B in this APK).
- Library: twenty identical four-second synthetic 360×640 H.264 clips from the host-side fake computer, which stays
  reachable.
- Without: `CompilationMode.None()`, no ahead-of-time code at all. This is harsher than the libraries' own profiles
  alone, which the APK carried before WP-19. With: `Partial(BaselineProfileMode.Require)`, the committed profile plus
  the libraries'.

Cold start to Home, 20 cold starts each, median (range):

| Measure | Without | With | NFR-02 |
|---|---|---|---|
| TTID, the first frame after the splash | 1001 ms (950–1064), CV 3.1 % | 802 ms (757–859), CV 3.6 % | — |
| TTFD, the catalogue read and the shelf's cards there | 2356 ms (1928–2923), CV 11.4 % | 1945 ms (1552–2472), CV 13.6 % | ≤ 1.5 s |
| For comparison: TTFD with Home's condition cut to the catalogue alone | 1523 ms (1358–2049), CV 8.9 % | 1205 ms (1021–1327), CV 7.4 % | — |

How TTFD is measured:
- TTFD is Home's `reportFullyDrawn` (WP-15, `HomeRules.fullyDrawn`). It waits for exactly two things: the catalogue is
  read, and the shelf shows the cards of its candidates, which first waits for every candidate's details.
- It does not wait for Keep watching, New on this phone or the Watch by change counts. These start from empty values and
  may arrive later; the first two sit above the shelf. Keep watching is absent at these cold starts, where nothing has
  been watched. New on this phone (up to three cards of the twenty clips, none watched yet) and the change counts are
  not, so they may still be drawing after the report.
- The measure block waits for ActivityTaskManager's "Fully drawn" line in the device log before it reads Home's screen.
  So none of the test's gestures or screen reads falls inside the time. `waitScrollBeforeFullDisplayCount` is 0 in all
  40 cold starts.

Why the earlier TTFD figures are discarded:
- Round 3's first version flung Home up and down while it loaded, to find the cards' row. It gave 2214 / 1846 ms with CV
  31 % / 24 %.
- A second version scrolled only after Home's screen went idle. That scroll still came before the report in 7 of 20 cold
  starts without the profile and 2 of 20 with it.
- Those cold starts took about a second longer: 2.8–3.7 s, against 1.5–2.6 s for the others. The others' medians were
  2272 / 1684 ms.

The comparison row was measured right after, on the same tree and with the same journeys. A local change of `fullyDrawn`
to the catalogue alone was built for that run only and is not committed. The results:
- On this emulator, the shelf's cards take about 830 ms without the profile and 740 ms with it after the catalogue
  (difference of the medians).
- All 40 cold starts with the shelf condition are over 1.5 s.
- To the catalogue alone, the profile brings TTFD under 1.5 s in all 20 cold starts. Without it, 13 of 20 are over.
- So NFR-02's "interactive Home" is not met on the emulator in either mode, and the shelf's cards are its largest part.
- Where their time goes inside the shelf is not measured. The shelf combines every candidate's detail flow (ten at these
  cold starts), then looks up a poster per card. That is for WP-15 to look at, and for WP-25 to measure on the phone.

Opening a lesson: the tap on a short's slip until the lesson shows its word. Two runs of 15 each, median (range):

| Measure | Without | With | NFR-02 |
|---|---|---|---|
| First lesson of the process | 603 ms (568–2765); 598 ms (571–746) | 561 ms (446–609); 609 ms (440–1049) | ≤ 500 ms |
| The same lesson again | 479 ms (436–1877); 495 ms (421–578) | 451 ms (352–623); 526 ms (349–919) | ≤ 500 ms |

- `LessonBenchmark` times this from the test, through accessibility events. These trail the app's frames by up to one of
  Compose's 100 ms event windows. So each value is an upper bound, and it includes the first frames of the sheet's
  slide.
- The first lesson misses the target in both runs and both modes. The repeat lies around the target.
- The two runs differ by more than the profile does. The outliers above 1 s fall in the host-load moments named above.
- The phone (WP-25) decides.

The feed: 10 iterations of ten swipes in one change across the clips, 525 to 1,352 frames each, animations on:

| Measure | Without | With | Target |
|---|---|---|---|
| Janky frames (`dumpsys gfxinfo`), median (range) | 17.5 % (13.7–24.1) | 18.7 % (15.4–23.0) | NFR-02: ≤ 5 % (≥ 95 % on time) |
| Frame time P50 / P90 / P95, medians | 17 / 29 / 57 ms | 16.5 / 29 / 65 ms | — |
| SC-08 swipe to sound, over 100 swipes: P50 / P90 / P99 (max) | 230 / 271 / 300 ms (301) | 222 / 271 / 320 ms (334) | ≤ 300 ms at p90 |
| Swipes left before their sound; last swipe unheard when the trace ended | 0; 0 | 0; 0 | — |
| Caption clock minus audio clock, every read (8,616 / 7,933): \|lag\| P50 / P90 / P99 (max) | 5 / 10 / 15 ms (117) | 5 / 10 / 14 ms (96) | SC-09: within 60 ms |
| Its mean; the median of each iteration's largest | −5.1 ms; 59.5 ms | −5.3 ms; 52.5 ms | — |

An earlier run, on the branch before the metric fixes, gave close figures: jank 14.9 / 16.8 % and SC-08 p90 257 / 257
ms.

Where SC-08 and SC-09 come from: the marks `:core:player`'s `FeedTrace` writes while the trace is recorded (WP-11).
- SC-08 is the async section `PhonoSwipeToSound`. It runs from the pool's settle on the next short to Media3's report of
  that short's sound, so each value is an upper bound. Its cookies are numbered across the process.
- The sections are read with SQL, open ones included, because `querySlices` drops every slice that has not ended. With
  every section counted, no swipe went without its sound. The last swipe of each iteration sounded before the trace
  ended (`swipesUnheardAtTraceEndCount` 0).
- SC-08 is met at p90 in both modes, about 30 ms short of the limit.
- SC-09's figure is the counter `PhonoCaptionLagMs`. At every read of the captions' clock, it compares that clock with
  the audio clock: the swiped short's start, plus the wall time since Media3's playout start for it.
- Media3 derives that start from the same audio-track position that drives the player's position. So a constant error in
  the audio output's latency cancels out; this is the method of `CaptionClockTest`.
- So the caption clock read is within 60 ms of the audio clock at P99 (single reads up to 117 / 96 ms). That leaves out
  the frame that draws the highlight (frame time P95 57–65 ms here, P99 150 ms) and the output latency. SC-09's verdict
  is WP-25's, on the phone. For the same reason, "the profile changes nothing in SC-09" is close to true by
  construction.
- On a debug build, `:core:player`'s own tests measured swipe to sound at p90 116 ms over 50 swipes (round 3) and the
  caption clock within −12 to 0 ms (round 2). The app's figures are higher. The likely reasons are not separated: the
  section ends at Media3's report, after the sound started, and the app's feed does more per swipe than the pool alone
  (Watch's state and card, the progress it writes).

The profile changes nothing measurable in the feed on this emulator (jank, SC-08). There is a hypothesis, not tested:
the swipes are bound by the emulator's virtual GPU (`gpu=host` under WHPX) and by the playback pipeline, not by code the
profile compiles. The Perfetto traces that would show it do not copy from a worktree (path length). The 95 % on time is
not met in either mode here.

The rest of NFR-02 is measured elsewhere or left to the phone:
- Preparing the shorts of the largest real analysis (614 s, 4.8 MB) ≤ 1.5 s off the UI thread. This is measured on the
  JVM by `:core:corpus`'s `PreparationBudgetTest` (WP-10) and `:core:analysis`'s `ParseTimeTest` (WP-12). It is not
  measured on the emulator, because the host-side fake computer serves only its short synthetic analyses, never a real
  one. WP-25 measures it on the phone with the real computer's analyses.
- A set or a Practice session generated ≤ 1 s with 20 clips. No test measures it yet. The emulator's twenty clips are
  identical copies of one synthetic clip with three phrases, which would not load the generators as twenty real clips
  do, and the generators (WP-14) write no trace mark. WP-25's instrumented timers on the phone measure it.

These are emulator figures (WHPX, `gpu=host`, ATD image), not the phone's. WP-25 measures NFR-02 on the test phone, the
real target.

To measure again, run this from `android/` at a quiet moment:
`python scripts/device-qa/gmd_lock.py -- ./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest`. The results are
in `baselineprofile/build/outputs/managed_device_android_test_additional_output/benchmarkqa/pixel9Api36/`.
