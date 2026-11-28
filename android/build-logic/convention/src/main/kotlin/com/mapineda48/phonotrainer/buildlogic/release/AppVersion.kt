package com.mapineda48.phonotrainer.buildlogic.release

/**
 * Version N and N+1 of one tree for the update test (X-AC7; architecture 20.5): the Gradle properties
 * [VERSION_CODE_PROPERTY] and [VERSION_NAME_PROPERTY] replace `app/build.gradle.kts`'s `versionCode` and `versionName`
 * in every variant of the build they are passed to. Everything else (code, signing key) stays the same, so N+1 installs
 * over N as a later release would.
 */
object AppVersion {
  const val VERSION_CODE_PROPERTY = "phonotrainer.versionCode"
  const val VERSION_NAME_PROPERTY = "phonotrainer.versionName"

  /** Android's largest `versionCode` (Google Play's limit; the platform takes any positive int). */
  const val MAX_VERSION_CODE = 2_100_000_000

  /** The `versionCode` [value] names, or why it cannot be one. */
  fun versionCode(value: String): Result<Int> {
    val code = value.trim().toIntOrNull()
    return if (code != null && code in 1..MAX_VERSION_CODE) {
      Result.success(code)
    } else {
      Result.failure(
        IllegalArgumentException(
          "-P$VERSION_CODE_PROPERTY=$value is not a version code: a whole number from 1 to $MAX_VERSION_CODE",
        ),
      )
    }
  }

  /** The `versionName` [value] names, or why it cannot be one (it is shown in About and sent to the computer). */
  fun versionName(value: String): Result<String> {
    val name = value.trim()
    return if (name.isNotEmpty() && name.length <= MAX_VERSION_NAME && name.all(::isNameCharacter)) {
      Result.success(name)
    } else {
      Result.failure(
        IllegalArgumentException(
          "-P$VERSION_NAME_PROPERTY=$value is not a version name: up to $MAX_VERSION_NAME letters, digits and . _ + -",
        ),
      )
    }
  }

  /**
   * The file name a staged APK takes: `phonotrainer-<build type>-<versionCode>-<versionName>[-unsigned].apk`, so
   * version N and N+1 sit side by side.
   */
  fun stagedName(buildType: String, versionCode: Int?, versionName: String?, unsigned: Boolean): String =
    "phonotrainer-$buildType-${versionCode ?: 0}-${versionName ?: "unnamed"}" + (if (unsigned) "-unsigned" else "") + ".apk"

  private const val MAX_VERSION_NAME = 40

  /** ASCII letters and digits and `._+-`: a name that reads the same in every log, file name and header. */
  private fun isNameCharacter(c: Char): Boolean = c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c in "._+-"
}
