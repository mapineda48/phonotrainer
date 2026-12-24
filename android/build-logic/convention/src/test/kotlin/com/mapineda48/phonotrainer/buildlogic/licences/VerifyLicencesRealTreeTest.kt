package com.mapineda48.phonotrainer.buildlogic.licences

import com.google.common.truth.Truth.assertThat
import groovy.json.JsonOutput
import java.io.File
import org.gradle.api.GradleException
import org.gradle.kotlin.dsl.register
import org.gradle.testfixtures.ProjectBuilder
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * `verifyLicences` (the task, not only its functions) on copies of the real tree: the repository's
 * `THIRD-PARTY-NOTICES.md`, `:core:designsystem`'s `assets/licenses/` and `res/font/`. It passes on them as they are,
 * and each planted fault of work-plan WP-19's proof (X-AC3) fails it: a library missing from 7.2, a 7.2 row with no
 * library, a font file missing from `bundled.json`, a wrong font SHA-256, a 7.3 row missing, a licence text missing.
 * Each fault is planted on a component the copied `bundled.json` names, so a font added, renamed or updated in a
 * consistent tree (WP-03) changes nothing here.
 *
 * The build-logic test task names the three paths (relative to its working directory, build-logic/convention). The
 * release report is the app's generated asset, which an included build cannot ask for; here it is made from the real
 * 7.2 table, and `:app:verifyLicences` compares the real report with that table in `check`.
 */
class VerifyLicencesRealTreeTest {
  @get:Rule
  val temporary = TemporaryFolder()

  private lateinit var notices: File
  private lateinit var licences: File
  private lateinit var fonts: File
  private lateinit var libraries: List<Map<String, String>>

  /** The components of the copied `bundled.json`; each fault is planted on whatever the tree holds when it runs. */
  private lateinit var bundled: List<LicenceCheck.Bundled>

  @Before
  fun copyTheRealTree() {
    val copy = temporary.newFolder("tree")
    notices = realPath("notices").copyTo(File(copy, "THIRD-PARTY-NOTICES.md"))
    licences = File(copy, "licenses").also { realPath("licences").copyRecursively(it) }
    fonts = File(copy, "font").also { realPath("fonts").copyRecursively(it) }
    libraries = LicenceCheck.table(LicenceCheck.section(notices.readText(), LicenceCheck.LIBRARIES_HEADING)!!)
    bundled = LicenceCheck.parseBundled(File(licences, BUNDLED_JSON).readText())
  }

  @Test
  fun theRealTreePasses() {
    val result = verify(report(libraries))

    // Not vacuous: the real 7.2 lists the app's runtime libraries, and bundled.json at least one font with its files.
    assertThat(libraries.size).isAtLeast(100)
    assertThat(fontComponents()).isNotEmpty()
    assertThat(result.readLines().first()).isEqualTo(
      "Licence check passed: ${libraries.size} runtime libraries (notices 7.2), ${bundled.size} bundled components " +
        "(notices 7.3).",
    )
  }

  @Test
  fun aLibraryMissingFrom72Fails() {
    val dropped = libraries.first().getValue("coordinates")
    notices.writeText(notices.readLines().filterNot { "`$dropped`" in it }.joinToString("\n"))

    assertThat(failure(report(libraries))).contains("Notices 7.2 is missing `$dropped`")
  }

  @Test
  fun a72RowWithNoLibraryFails() {
    val gone = libraries.last().getValue("coordinates")

    assertThat(failure(report(libraries.dropLast(1))))
      .contains("Notices 7.2 lists `$gone`, which is not on the release runtime classpath; remove its row")
  }

  @Test
  fun aFontFileMissingFromBundledJsonFails() {
    val shipped = fontComponents().first().fonts.keys.first()
    val planted = "planted_${shipped.substringBeforeLast('.')}.${shipped.substringAfterLast('.')}"
    File(fonts, shipped).copyTo(File(fonts, planted))

    assertThat(failure(report(libraries)))
      .contains("Font file $planted ships in res/font/ but bundled.json does not list it")
  }

  @Test
  fun aWrongFontSha256Fails() {
    val component = fontComponents().last()
    val name = component.fonts.keys.first()
    val font = File(fonts, name)
    font.writeBytes(font.readBytes().also { it[it.size - 1] = (it[it.size - 1] + 1).toByte() })

    assertThat(failure(report(libraries)))
      .contains("The SHA-256 of $name differs from bundled.json (`${component.name}`)")
  }

  @Test
  fun a73RowMissingFails() {
    val component = bundled.first()
    val row = LicenceCheck.section(notices.readText(), LicenceCheck.BUNDLED_HEADING)!!
      .single { it.trim().removePrefix("|").substringBefore('|').trim() == component.name }
    notices.writeText(notices.readLines().filterNot { it == row }.joinToString("\n"))

    assertThat(failure(report(libraries)))
      .contains("Notices 7.3 is missing `${component.name}` ${component.version} (${component.licence})")
  }

  @Test
  fun aLicenceTextMissingFails() {
    val component = bundled.first()
    assertThat(File(licences, component.licenceFile).delete()).isTrue()

    assertThat(failure(report(libraries)))
      .contains("The licence text ${component.licenceFile} of `${component.name}` is missing from assets/licenses/")
  }

  // -----------------------------------------------------------------------------------------------------------------

  private fun failure(report: File): String =
    assertThrows(GradleException::class.java) { verify(report) }.message.orEmpty()

  /** The font families of `bundled.json` that list files, in its order. */
  private fun fontComponents(): List<LicenceCheck.Bundled> =
    bundled.filter { it.kind == "font" && it.fonts.isNotEmpty() }

  /** Runs the task's action on the copies, as `:app:verifyLicences` runs it on the tree; returns its result file. */
  private fun verify(report: File): File {
    val project = ProjectBuilder.builder().withProjectDir(temporary.newFolder()).build()
    val task = project.tasks.register<VerifyLicences>("verifyLicences") {
      this.report.set(report)
      this.notices.set(this@VerifyLicencesRealTreeTest.notices)
      licenceFiles.from(project.fileTree(licences))
      fontFiles.from(project.fileTree(fonts))
      // Gradle creates an output's directory before the action runs; calling the action directly, the test does.
      result.set(File(temporary.newFolder(), "verifyLicences.txt"))
    }.get()
    task.verify()
    return task.result.get().asFile
  }

  /** An AboutLibraries report with one library per 7.2 row, each licence keyed by its SPDX id. */
  private fun report(rows: List<Map<String, String>>): File {
    val licences = rows.flatMap { LicenceCheck.spdxIds(it.getValue("licence")) }.toSortedSet()
    val json = mapOf(
      "licenses" to licences.associateWith { mapOf("spdxId" to it, "hash" to it) },
      "libraries" to rows.map { row ->
        mapOf(
          "uniqueId" to row.getValue("coordinates"),
          "artifactVersion" to row.getValue("version"),
          "name" to row["library"].orEmpty(),
          "licenses" to LicenceCheck.spdxIds(row.getValue("licence")).toList(),
        )
      },
    )
    return temporary.newFile().apply { writeText(JsonOutput.toJson(json)) }
  }

  private companion object {
    const val BUNDLED_JSON = "bundled.json"
  }

  private fun realPath(name: String): File {
    val path = checkNotNull(System.getProperty("phonotrainer.realTree.$name")) {
      "The build-logic test task sets phonotrainer.realTree.$name (build-logic/convention/build.gradle.kts)"
    }
    return File(path).also { check(it.exists()) { "$it does not exist" } }
  }
}
