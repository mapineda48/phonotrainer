package com.mapineda48.phonotrainer.qasmoke

/**
 * The app's test tags this black box finds its way by. Nothing of the app is on the test APK's classpath (architecture
 * 21.6), so each is written out here with the constant it mirrors; the shell exposes tags as resource ids, and tags are
 * part of the test contract (work-plan 2.6), so a renamed tag fails these tests rather than passing silently.
 */
internal object AppTags {
  const val APP = "com.mapineda48.phonotrainer"

  // OnboardingTags
  const val SKIP = "onboarding.welcome.skip"
  const val WELCOME = "destination.welcome"

  // ShellTags: tab(Tab.HOME) and destination(key)
  const val HOME_TAB = "shell.tab.home"
  const val HOME = "destination.home"
  const val CONNECT = "destination.connect"
  const val LIBRARY = "destination.library"
  const val CLIP = "destination.clip"
  const val WATCH = "destination.watch"
  const val ADD_CLIP = "destination.addClip"
  const val REQUESTS = "destination.requests"
  const val REQUEST_DETAIL = "destination.requestDetail"
  const val SETTINGS = "destination.settings"
  const val YOUR_COMPUTER = "destination.yourComputer"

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
  const val HOME_LIBRARY = "home.home.library"
  const val HOME_ADD_PASTE = "home.home.add.paste"
  const val HOME_SETTINGS = "home.home.settings"

  // LibraryTags and ClipCardTags (:core:ui)
  const val LIBRARY_LIST = "library.list.list"

  /** The prefix of `LibraryTags.request(id)`: a row of the Library's "In progress" group. */
  const val LIBRARY_REQUEST_PREFIX = "library.list.request."
  fun libraryRow(jobId: String) = "library.list.row.$jobId"
  const val CLIP_OPEN = "ui.clip.open"
  const val CLIP_LIST = "library.clip.list"
  const val CLIP_WATCH = "library.clip.watch"

  // WatchTags
  const val PLAY_PAUSE = "watch.card.playPause"
  const val PROGRESS = "watch.card.progress"
  const val WATCH_ERROR = "watch.card.error"
  const val COACH_GOT_IT = "ui.coach.gotIt"

  // RequestsTags and RequestRowTags (:core:ui)
  const val ADD_LINK = "requests.add.link"
  const val ADD_SUBMIT = "requests.add.submit"
  const val ADD_QUESTION = "requests.add.question"
  const val ADD_DONE = "requests.add.done"
  const val ADD_SEE_REQUESTS = "requests.add.done.requests"
  const val REQUESTS_LIST = "requests.requests.list"
  const val REQUESTS_EMPTY = "requests.requests.empty"

  /** The prefix of `RequestsTags.request(id)`: the card of a request. */
  const val REQUEST_CARD_PREFIX = "requests.requests.request."
  const val REQUEST_OPEN = "ui.request.open"
  fun milestone(name: String) = "requests.detail.milestone.$name"
  const val DETAIL_CARD = "requests.detail.card"
  const val REQUEST_STATE = "ui.request.state"
  const val REQUEST_BODY = "ui.request.body"

  /** `RequestRowTags.action(action)`: the button of a request's action ("CANCEL", "TRY_AGAIN", "REMOVE"). */
  fun requestAction(action: String) = "ui.request.action.$action"

  // SettingsTags, and ConnectionTags (:core:ui)
  const val SETTINGS_PAGE = "settings.settings.page"
  const val SETTINGS_COMPUTER = "settings.settings.computer"
  const val COMPUTER_LIST = "settings.computer.list"
  const val COMPUTER_FORGET = "settings.computer.forget"
  const val COMPUTER_FORGOTTEN = "settings.computer.forgotten"
  const val COMPUTER_NONE = "settings.computer.none"
  const val CONNECTION_STATUS = "ui.connection.status"

  /** `ConnectionTags.action(SEE_REQUESTS)`: the status card's request counts, which open Requests. */
  const val SEE_REQUESTS = "ui.connection.action.SEE_REQUESTS"

  // ShareTags
  const val SHARE_SHEET = "share.sheet.sheet"
  const val SHARE_PRIMARY = "share.sheet.primary"
  const val SHARE_DONE = "share.sheet.done"
  const val SHARE_NOTICE = "share.sheet.notice"
}
