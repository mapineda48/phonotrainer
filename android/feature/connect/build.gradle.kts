// :feature:connect: Connect to your computer (docs/phone-link.md 4, P-06) and Connection details (P-07) (architecture 2.2).
plugins {
  id("phonotrainer.android.feature")
}

dependencies {
  // BackHandler: system Back ends a pairing and returns to the code before it leaves the page.
  implementation(libs.androidx.activity.compose)
}
