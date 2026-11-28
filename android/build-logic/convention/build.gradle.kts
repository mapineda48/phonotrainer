import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
  `kotlin-dsl`
}

group = "com.mapineda48.phonotrainer.buildlogic"

// The plugins compile for Java 17, the oldest JDK a Gradle daemon of this build runs on.
java {
  sourceCompatibility = JavaVersion.VERSION_17
  targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
  compilerOptions {
    jvmTarget = JvmTarget.JVM_17
  }
}

dependencies {
  // compileOnly: the root build puts these plugins on the classpath once (android/build.gradle.kts), so the
  // convention plugins and the modules share one copy of each.
  compileOnly(libs.android.gradlePlugin)
  compileOnly(libs.kotlin.gradlePlugin)
  compileOnly(libs.room.gradlePlugin)
  compileOnly(libs.aboutlibraries.gradlePlugin)
  compileOnly(libs.androidx.baselineprofile.gradlePlugin)

  // The licence check's own tests (architecture 20.6): every planted fault of work-plan WP-19's proof fails it.
  testImplementation(libs.junit)
  testImplementation(libs.truth)
}

// The licence check's real-tree tests (VerifyLicencesRealTreeTest) read the repository's notices and
// :core:designsystem's licence texts and fonts. The paths are relative to the test's working directory (this project),
// so the test task stays relocatable across copies of the repository; they are inputs, so the tests rerun on a change.
val realTree = mapOf(
  "notices" to "../../../THIRD-PARTY-NOTICES.md",
  "licences" to "../../core/designsystem/src/main/assets/licenses",
  "fonts" to "../../core/designsystem/src/main/res/font",
)

tasks {
  test {
    useJUnit()
    maxHeapSize = "512m"
    inputs.file(realTree.getValue("notices")).withPropertyName("realNotices").withPathSensitivity(PathSensitivity.NONE)
    inputs.dir(realTree.getValue("licences")).withPropertyName("realLicences").withPathSensitivity(PathSensitivity.RELATIVE)
    inputs.dir(realTree.getValue("fonts")).withPropertyName("realFonts").withPathSensitivity(PathSensitivity.RELATIVE)
    realTree.forEach { (name, path) -> systemProperty("phonotrainer.realTree.$name", path) }
  }
  validatePlugins {
    enableStricterValidation = true
    failOnWarning = true
  }
}

// Architecture 2.3: the eleven convention plugins, plus the Baseline Profile producer of 21.6 for :baselineprofile.
// Module build files apply one or two of them and list their module dependencies; no build file outside build-logic
// configures Android, Kotlin or a version.
gradlePlugin {
  plugins {
    register("androidBaselineProfile") {
      id = "phonotrainer.android.baselineprofile"
      implementationClass = "AndroidBaselineProfileConventionPlugin"
    }
    register("androidApplication") {
      id = "phonotrainer.android.application"
      implementationClass = "AndroidApplicationConventionPlugin"
    }
    register("androidLibrary") {
      id = "phonotrainer.android.library"
      implementationClass = "AndroidLibraryConventionPlugin"
    }
    register("androidLibraryInstrumented") {
      id = "phonotrainer.android.library.instrumented"
      implementationClass = "AndroidLibraryInstrumentedConventionPlugin"
    }
    register("androidTest") {
      id = "phonotrainer.android.test"
      implementationClass = "AndroidTestConventionPlugin"
    }
    register("androidTestHostComputer") {
      id = "phonotrainer.android.test.hostcomputer"
      implementationClass = "AndroidTestHostComputerConventionPlugin"
    }
    register("androidCompose") {
      id = "phonotrainer.android.compose"
      implementationClass = "AndroidComposeConventionPlugin"
    }
    register("androidFeature") {
      id = "phonotrainer.android.feature"
      implementationClass = "AndroidFeatureConventionPlugin"
    }
    register("androidHilt") {
      id = "phonotrainer.android.hilt"
      implementationClass = "AndroidHiltConventionPlugin"
    }
    register("androidRoom") {
      id = "phonotrainer.android.room"
      implementationClass = "AndroidRoomConventionPlugin"
    }
    register("jvmLibrary") {
      id = "phonotrainer.jvm.library"
      implementationClass = "JvmLibraryConventionPlugin"
    }
    register("kotlinSerialization") {
      id = "phonotrainer.kotlin.serialization"
      implementationClass = "KotlinSerializationConventionPlugin"
    }
  }
}
