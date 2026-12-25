// Network monitor, UDP discovery, the probe state machine, pairing and background restrictions (architecture 6;
// WP-07). Reaches the computer only through :core:network-api; the clips and requests a forgotten computer leaves
// are updated in :core:database's library database.
// Beside them, the phone's door (docs/phone-link.md 5.2, 6): only Android can say how a socket leaves when mobile data is
// the default network, so its instrumented test runs on the managed device under the GMD lock.
plugins {
  id("phonotrainer.android.library.instrumented")
  id("phonotrainer.android.hilt")
}

dependencies {
  implementation(project(":core:domain"))
  implementation(project(":core:common"))
  implementation(project(":core:network-api"))
  implementation(project(":core:datastore"))
  implementation(project(":core:database"))

  implementation(libs.kotlinx.coroutines.android)
  implementation(libs.kotlinx.serialization.json)
  implementation(libs.androidx.lifecycle.process)
  implementation(libs.androidx.work.runtime.ktx)
  implementation(libs.androidx.room.runtime)
  implementation(libs.androidx.room.ktx)

  testImplementation(project(":core:testing-jvm"))
  testImplementation(libs.turbine)
  testImplementation(libs.androidx.work.testing)

  androidTestImplementation(project(":core:testing-jvm"))
}

// The pairing and the probes of docs/phone-link.md are tested against the vectors the computer is tested against, read
// where they are. As an input of the tests, a change in them runs the tests again.
tasks.withType<Test>().configureEach {
  inputs.file(layout.projectDirectory.file("../../../crates/link/tests/vectors.json"))
    .withPropertyName("linkVectors")
    .withPathSensitivity(PathSensitivity.NONE)
}
