// :feature:home (architecture 2.2). At the contract freeze it holds stub destinations only.
plugins {
  id("phonotrainer.android.feature")
}

dependencies {
  // ReportDrawnWhen: Home reports when it is fully drawn (spec NFR-02, architecture 21.6).
  implementation(libs.androidx.activity.compose)
}
