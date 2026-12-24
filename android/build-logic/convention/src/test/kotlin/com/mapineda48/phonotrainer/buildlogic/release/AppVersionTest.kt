package com.mapineda48.phonotrainer.buildlogic.release

import com.google.common.truth.Truth.assertThat
import org.junit.Test

/** The version properties of the update test (X-AC7) and the names of the staged APKs. */
class AppVersionTest {
  @Test
  fun aVersionCodeIsAWholeNumberAndroidAccepts() {
    assertThat(AppVersion.versionCode("2").getOrNull()).isEqualTo(2)
    assertThat(AppVersion.versionCode(" 2100000000 ").getOrNull()).isEqualTo(2_100_000_000)

    listOf("0", "-1", "2100000001", "1.5", "two", "").forEach { value ->
      assertThat(AppVersion.versionCode(value).exceptionOrNull()?.message).isEqualTo(
        "-Pphonotrainer.versionCode=$value is not a version code: a whole number from 1 to 2100000000",
      )
    }
  }

  @Test
  fun aVersionNameIsShortAsciiText() {
    assertThat(AppVersion.versionName("0.1.0-update+2").getOrNull()).isEqualTo("0.1.0-update+2")

    listOf("", "0.1 beta", "0.1.0/next", "0.1.0-naïve", "x".repeat(41)).forEach { value ->
      assertThat(AppVersion.versionName(value).isFailure).isTrue()
    }
  }

  @Test
  fun stagedApksCarryTheirBuildTypeAndVersion() {
    assertThat(AppVersion.stagedName("release", 2, "0.1.0-update", unsigned = false))
      .isEqualTo("phonotrainer-release-2-0.1.0-update.apk")
    assertThat(AppVersion.stagedName("release", 1, "0.1.0", unsigned = true))
      .isEqualTo("phonotrainer-release-1-0.1.0-unsigned.apk")
    assertThat(AppVersion.stagedName("qa", null, null, unsigned = false)).isEqualTo("phonotrainer-qa-0-unnamed.apk")
  }
}
