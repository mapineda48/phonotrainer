package com.mapineda48.phonotrainer.baselineprofile

/**
 * The app's test tags these journeys find their way by. Nothing of the app is on the test APK's classpath (architecture
 * 21.6), so each is written out here with the constant it mirrors; the shell exposes tags as resource ids, and tags are
 * part of the test contract (work-plan 2.6), so a renamed tag fails these journeys rather than passing silently.
 */
internal object AppTags {
  const val APP = "com.mapineda48.phonotrainer"

  // OnboardingTags
  const val SKIP = "onboarding.welcome.skip"

  // ShellTags: destination(key), and the bottom bar's tabs
  const val TAB_HOME = "shell.tab.home"
  const val WELCOME = "destination.welcome"
  const val HOME = "destination.home"
  const val CONNECT = "destination.connect"
  const val LIBRARY = "destination.library"
  const val WATCH = "destination.watch"

  // LessonTags: the lesson the feed opens is a sheet in its own window, outside the shell's destination frame.
  const val LESSON_SHEET = "lesson.sheet.root"

  /** The lesson's word, in its header once the lesson is read (while it loads, the sheet shows a placeholder). */
  const val LESSON_WORD = "lesson.header.word"

  // ConnectTags
  const val CONNECT_PAGE = "connect.connect.page"
  const val ENTER_ADDRESS = "connect.connect.enterAddress"
  const val ADDRESS = "connect.connect.address"
  const val CHECK = "connect.connect.check"
  const val ADDRESS_RESULT = "connect.connect.addressResult"
  const val NOT_ON_WIFI = "connect.connect.notOnWifi"
  const val CODE = "connect.connect.code"
  const val CODE_ERROR = "connect.connect.codeError"
  const val CONNECT_BUTTON = "connect.connect.connect"
  const val SUCCESS = "connect.connect.success"
  const val SUCCESS_ACTION = "connect.connect.successAction"

  // HomeTags
  const val HOME_PAGE = "home.home.page"

  /** The "Your clips" shelf's block: its heading from Home's first frame, then its loading gate or its cards. */
  const val HOME_SHELF_BLOCK = "home.home.block.shelf"

  /** The shelf's row of clip cards, there once the cards are (Home then reports itself fully drawn). */
  const val HOME_SHELF_ROW = "home.home.shelf.row"
  const val HOME_ALL_CLIPS = "home.home.library"
  const val TODAY_BLOCK = "home.home.block.today"
  const val TODAY_START = "home.home.today.start"
  const val TODAY_ANOTHER = "home.home.today.another"

  // LibraryTags
  const val LIBRARY_LIST = "library.list.list"
  const val LIBRARY_COUNT = "library.list.count"
  const val LIBRARY_ON_PHONE = "library.list.filter.ON_THIS_PHONE"

  // LearnTags: a change's page, and its "Watch examples"
  const val PHENOMENON_LIST = "learn.phenomenon.list"
  const val PHENOMENON_EXAMPLES = "learn.phenomenon.examples"

  // WatchTags and UiTags (:core:ui)
  const val FEED_MODE_PICKER = "watch.feed.modePicker"
  const val FEED_PAGER = "watch.feed.pager"
  const val FEED_POSITION = "watch.feed.position"
  const val FEED_NEXT = "watch.feed.next"
  const val FEED_PREVIOUS = "watch.feed.previous"

  /** A short's progress bar, a range from 0 to 1 that moves on only while its sound plays. */
  const val FEED_PROGRESS = "watch.card.progress"
  const val QUESTION = "watch.question.card"
  const val SLIP = "watch.card.slip"

  /** The change chip of the current short's slip; it opens the change's page in Learn. */
  const val CHANGE_CHIP = "ui.chip.change"

  /** A short's captions; the current short's coach mark ([COACH]) sits in them and comes with the same state. */
  const val CAPTIONS = "watch.card.captions"
  const val COACH = "watch.card.coach"
  const val COACH_GOT_IT = "ui.coach.gotIt"
}
