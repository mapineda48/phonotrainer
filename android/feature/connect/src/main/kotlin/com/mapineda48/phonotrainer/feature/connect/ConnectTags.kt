package com.mapineda48.phonotrainer.feature.connect

/** Test tags of :feature:connect ("connect.<screen>.<element>", work-plan 2.6). */
object ConnectTags {
  /** The Connect page's list (P-06). */
  const val PAGE = "connect.connect.page"

  /** What to do on the computer. */
  const val STEPS = "connect.connect.steps"

  /** The computer this phone is connected to already, or was with the old application. */
  const val PAIRED = "connect.connect.paired"

  /** The code, the phone's name and "Connect". */
  const val CODE = "connect.connect.code"
  const val DEVICE_NAME = "connect.connect.deviceName"
  const val CONNECT = "connect.connect.connect"

  /** Waiting for the computer to call, with what to check; "Cancel" here and while the computer has to confirm. */
  const val LISTENING = "connect.connect.listening"
  const val CHECKLIST = "connect.connect.checklist"
  const val CHECKING = "connect.connect.checking"
  const val CANCEL = "connect.connect.cancel"

  /** The six digits, "Yes, it's the same" and "No", and the note about USB. */
  const val COMPARING = "connect.connect.comparing"
  const val DIGITS = "connect.connect.digits"
  const val SAME = "connect.connect.same"
  const val DIFFERENT = "connect.connect.different"
  const val OVER_USB = "connect.connect.overUsb"

  /** Success: "Connected to {name}" and "Go to Home". */
  const val SUCCESS = "connect.connect.success"
  const val SUCCESS_ACTION = "connect.connect.successAction"

  /** Nothing was connected: why, "Try again" with the same code, and the way to type another. */
  const val FAILED = "connect.connect.failed"
  const val TRY_AGAIN = "connect.connect.tryAgain"
  const val NEW_CODE = "connect.connect.newCode"

  /** First run: "Not now" and its sentence. */
  const val NOT_NOW = "connect.connect.notNow"

  /** Connection details (P-07). */
  const val DETAILS = "connect.details.page"
  const val DETAILS_WHY = "connect.details.why"
  const val DETAILS_LAST_PROBE = "connect.details.lastProbe"
  const val DETAILS_CHECK_NOW = "connect.details.checkNow"
  const val DETAILS_ADDRESS_CHANGED = "connect.details.addressChanged"
  const val DETAILS_FACTS = "connect.details.facts"
  const val DETAILS_ADDRESS = "connect.details.address"
  const val DETAILS_PHONE_ADDRESS = "connect.details.phoneAddress"
  const val DETAILS_SERVER_ID = "connect.details.serverId"
  const val DETAILS_API = "connect.details.api"
  const val DETAILS_COUNTS = "connect.details.counts"
  const val DETAILS_BACKGROUND = "connect.details.background"
  const val DETAILS_DECODERS = "connect.details.decoders"
  const val DETAILS_COPY = "connect.details.copy"
  const val DETAILS_COPIED = "connect.details.copied"

  /** Kept from the contract freeze: the link to Connection details. */
  const val LINK_DETAILS = "connect.connect.details"
}
