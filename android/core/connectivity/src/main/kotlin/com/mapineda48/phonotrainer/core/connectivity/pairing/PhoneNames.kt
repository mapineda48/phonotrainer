package com.mapineda48.phonotrainer.core.connectivity.pairing

import android.os.Build
import javax.inject.Inject

/**
 * The name this phone gives of itself when it pairs (docs/phone-link.md 4.2). The computer shows it next to the six
 * digits, so it accepts none that could be taken for them or hide anything. The same rule is kept here, because the
 * phone shows and stores the name that the computer lists.
 */
internal class PhoneNames(private val model: String) {
  @Inject constructor() : this(Build.MODEL.orEmpty())

  /** [typed] as the computer will list it: never empty, nor without a letter. */
  fun toSend(typed: String): String = listOf(typed, model).firstNotNullOfOrNull(::clean) ?: FALLBACK

  private fun clean(name: String): String? {
    val visible = codePoints(name).filterNot { Character.getType(it).toByte() in INVISIBLE }
    val withoutDigits = if (visible.count(::isNumber) >= DIGITS_SHOWN) visible.filterNot(::isNumber) else visible
    val trimmed = withoutDigits.dropWhile(::isSpace).take(MAX_CHARACTERS).dropLastWhile(::isSpace)
    return trimmed.takeIf { it.any(Character::isLetter) }?.joinToString("") { String(Character.toChars(it)) }
  }

  private fun codePoints(text: String): List<Int> = text.codePoints().toArray().asList()

  private fun isSpace(codePoint: Int) = Character.isWhitespace(codePoint) || Character.isSpaceChar(codePoint)

  private fun isNumber(codePoint: Int): Boolean = Character.getType(codePoint).toByte() in NUMBERS

  private companion object {
    const val FALLBACK = "Android phone"

    /** The computer counts characters of Unicode, not units of UTF-16. */
    const val MAX_CHARACTERS = 60

    /** As many digits as the two screens show: a name with these loses all it has. */
    const val DIGITS_SHOWN = 6

    /** Half of a character is none (`SURROGATE`): JSON could not carry it. */
    val INVISIBLE = setOf(
      Character.CONTROL, Character.FORMAT, Character.LINE_SEPARATOR, Character.PARAGRAPH_SEPARATOR, Character.SURROGATE,
      Character.UNASSIGNED, Character.PRIVATE_USE,
    )
    val NUMBERS = setOf(Character.DECIMAL_DIGIT_NUMBER, Character.LETTER_NUMBER, Character.OTHER_NUMBER)
  }
}
