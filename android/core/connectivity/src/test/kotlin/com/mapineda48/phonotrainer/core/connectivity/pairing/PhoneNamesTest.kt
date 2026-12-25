package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.google.common.truth.Truth.assertThat
import org.junit.Test

/** The name a phone sends is one the computer takes as it is (`crates/link/src/pairing/routes.rs`). */
class PhoneNamesTest {
  private val names = PhoneNames("Pixel 9 Pro")

  @Test
  fun anOrdinaryNameIsSentAsItIs() {
    for (name in listOf("Pixel 9", "Ana's phone", "M\u00f3vil 2", "\u96fb\u8a71", "Phone \ud83d\udcf1")) {
      assertThat(names.toSend(name)).isEqualTo(name)
    }
    assertThat(names.toSend("  Pixel 9\u00a0 ")).isEqualTo("Pixel 9")
  }

  @Test
  fun nothingInvisibleIsSent() {
    assertThat(names.toSend("Pi\u200bxel\n\u202e 9\u2028")).isEqualTo("Pixel 9")
    // Half of a character is not one: JSON cannot carry it.
    assertThat(names.toSend("Pixel\ud83d")).isEqualTo("Pixel")
  }

  @Test
  fun sixDigitsOrMoreAreNoneAndFiveAreFine() {
    assertThat(names.toSend("482 913 is right")).isEqualTo("is right")
    assertThat(names.toSend("Tab 48291")).isEqualTo("Tab 48291")
    // Other scripts have digits too, and other numbers look like them.
    assertThat(names.toSend("Tab \u0664\u0668\u0662\u0669\u0661\u0663")).isEqualTo("Tab")
    assertThat(names.toSend("Tab \u2463\u2467\u2461\u2468\u2460\u2462")).isEqualTo("Tab")
  }

  @Test
  fun aNameWithoutLettersIsTheModel() {
    for (name in listOf("", "   ", "482913", "48 29", "\u200b", "\ud83d\udcf1", "-")) {
      assertThat(names.toSend(name)).isEqualTo("Pixel 9 Pro")
    }
  }

  @Test
  fun aModelThatWillNotDoEitherIsStillAName() {
    assertThat(PhoneNames("").toSend("482913")).isEqualTo("Android phone")
    assertThat(PhoneNames("2201116").toSend("")).isEqualTo("Android phone")
  }

  @Test
  fun atMostSixtyCharactersAndNeverHalfOfOne() {
    val sent = names.toSend("x".repeat(59) + "\ud83d\udcf1\ud83d\udcf1")
    assertThat(sent).isEqualTo("x".repeat(59) + "\ud83d\udcf1")
    assertThat(names.toSend("x".repeat(59) + " y")).isEqualTo("x".repeat(59))
  }
}
