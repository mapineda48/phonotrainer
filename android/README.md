# PhonoTrainer for Android

The Android client of PhonoTrainer: your analysed clips on the phone, studied as a feed of short vertical clips with a
home dashboard, lessons, practice and Learn pages, and new work (a shared YouTube or X link, a video or audio file)
sent to the PhonoTrainer server on your own computer when the phone is on your home Wi-Fi, or kept on the phone until
it is. Everything stays between the phone and your computer: no account, no cloud, no analytics.

This directory is an independent Gradle build inside the PhonoTrainer repository (GPL-3.0-or-later, like the rest of
it). The server side it talks to is the `phonotrainer` package at the repository root (its phone access is described
in the root `README.md`, "Phone access (Android client)").

| Document | What it holds |
|---|---|
| [`docs/product-spec.md`](docs/product-spec.md) | what the app does: features, acceptance criteria, non-functional requirements |
| [`docs/design.md`](docs/design.md) | the visual design system, screens and assets |
| [`docs/architecture.md`](docs/architecture.md) | modules, layers, persistence, networking, sync, testing, security |
| [`docs/server-contract.md`](docs/server-contract.md) | the HTTP and discovery contract with the computer |
| [`docs/work-plan.md`](docs/work-plan.md) | work packages, ownership of every file, the definition of done |
| [`SECURITY.md`](SECURITY.md) | the security posture, accepted risks and the release manifest's exported components |
| [`AGENTS.md`](AGENTS.md) | the rules every contributor and agent follows here |

## Requirements

- JDK 17 or newer to run Gradle (the build compiles with a JDK 17 toolchain and provisions one if it is missing).
- The Android SDK with `ANDROID_HOME` set (or `sdk.dir` in an ignored `local.properties`): platform 37, build tools
  35.0.0 or newer (`zipalign -P`), the SDK Command-line Tools (`apkanalyzer`; `sdkmanager "cmdline-tools;latest"`),
  and, for the managed-device tests, the emulator and the `aosp_atd` API 36 x86_64 system image (Gradle downloads it
  on the first run). On Windows the SDK usually lives in `%LOCALAPPDATA%\Android\Sdk`, and the emulator needs the
  **Windows Hypervisor Platform** optional feature, with virtualization on in the firmware: from an administrator
  PowerShell, `Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform`, then reboot.
- Python 3 for `scripts/` (standard library; Pillow, if installed, for device screenshots), the repository's
  virtual environment for `tools/reference/`, and Node.js 22 for the didactic-content drift check.

**Windows.** The commands in these documents are written for sh. On Windows, run `python` where they say `python3`
(there `python3` is only the Microsoft Store's alias) and `.venv\Scripts\python.exe` where they say
`.venv/bin/python`; from PowerShell or cmd, run `.\gradlew.bat` where they say `./gradlew` (Git Bash runs `./gradlew`
as written). The root `README.md` ("Setup from scratch") lists the tools to install, and long paths should be turned
on.

Android Studio opens this directory (`android/`), not the repository root. Phone and Android versions supported:
Android 10 (API 29) and later; the app targets API 36.

## Build and test

Every Gradle command runs from `android/` (`.\gradlew.bat` in place of `./gradlew` from PowerShell or cmd):

| Command | What it does |
|---|---|
| `./gradlew check` | unit and Robolectric tests of every module, lint, the licence check (`verifyLicences`) and its own tests, and the release dependency check (`verifyReleaseDependencies`) |
| `./gradlew lintDebug` | lint with warnings as errors and no baseline (`config/lint/lint.xml` lists the few ignored checks and why) |
| `./gradlew assembleDebug assembleRelease` | the debug APK and the R8-minified release APK, which `verifyReleaseApk` then measures and checks for 16 KB pages ("Release checks") |
| `./gradlew :core:content:verifyDidacticContent` | the bundled didactic content still matches the web client's sources |
| `./gradlew pixel9Api36DebugAndroidTest` | every managed-device suite on a headless managed emulator (no phone needed): the end-to-end suite of `:app` and the device tests of `:core:connectivity`, `:core:network`, `:core:player`, `:core:requests` and `:core:sync` |
| `./gradlew :app:pixel9Api36DebugAndroidTest` | the end-to-end suite of `:app` alone, the task to filter to an area |
| `./gradlew :qasmoke:pixel9Api36QaAndroidTest` | the black-box smoke of the release-like `qa` APK on the managed emulator |
| `./gradlew :app:generateBaselineProfile` | records the Baseline Profile on the managed emulator against the host-side fake computer, which its device task starts (`baselineprofile/README.md`) |
| `./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest` | cold start, the feed (frames, swipe to sound, caption lag) and the lesson, without and with the profile (same way) |

From the repository root, `make android-check` runs the checks a change must pass before it is merged (`check`,
`lintDebug`, both APKs, the content drift check once `:core:content` exists, the two `:baselineprofile` variants,
which no other task compiles, and the repository hygiene check).

Filter the end-to-end suite to one area by giving `./gradlew :app:pixel9Api36DebugAndroidTest` the property
`-Pandroid.testInstrumentationRunnerArguments.package=com.mapineda48.phonotrainer.e2e.<area>`. Without `:app:`, the
device tasks of `:core:connectivity`, `:core:network`, `:core:player`, `:core:requests` and `:core:sync` also run, with the same filter. One Gradle run tests
one package: the Android Gradle Plugin's test engine keeps only the first item of a `package=<a>,<b>` list, so give a
list to `gmd_lock.py`, which runs it one package at a time. Without `--rerun`, Gradle skips test tasks whose inputs did
not change. On a computer where several copies of the project build at once, run managed-device tasks one at a time
under the lock: `python3 scripts/device-qa/gmd_lock.py -- ./gradlew …` (on Windows, where the lock works too,
`python scripts/device-qa/gmd_lock.py -- ./gradlew …`: there too keep `./gradlew` as written, from any shell, and the
lock runs `gradlew.bat`).

## Build types

| Build type | Minified | Debuggable | Signed with | Installed on |
|---|---|---|---|---|
| `debug` | no | yes | the per-machine debug key | emulators |
| `qa` | yes (R8 and resource shrinking, as release) | no | the per-machine debug key | emulators (the `:qasmoke` target) |
| `nonMinifiedQa`, `benchmarkQa` | no; yes | no (both profileable) | the per-machine debug key | emulators (the `:baselineprofile` targets, made by the Baseline Profile plugin) |
| `release` | yes | no | the release key, when `keystore.properties` exists; otherwise unsigned | the test phone |

## Release signing

Release builds are signed with one stable key that never enters the repository. Create the key outside the repository
(for example with `keytool -genkeypair -keyalg RSA -keysize 4096 -validity 10000`), then create `android/keystore.properties`,
which `android/.gitignore` ignores, with four entries:

```properties
storeFile=<path of the keystore file, absolute or relative to android/>
storePassword=<the keystore's password>
keyAlias=<the key's alias>
keyPassword=<the key's password>
```

A properties file reads `\` as an escape, so on Windows write the path with forward slashes (`C:/keys/release.jks`)
or doubled backslashes.

`./gradlew assembleRelease` then signs the release APK; without the file the release APK is built unsigned. To use a
properties file kept elsewhere, pass `-Pphonotrainer.keystoreProperties=<path>`. Never commit the keystore, the
properties file or a password; the hygiene check and `android/.gitignore` refuse them. Only release-signed builds are
installed on the test phone, so a later release can always update it in place; `versionCode` only ever increases.

## Release checks

Three checks keep the release build what the spec says it is; each failure names what to change.

| Check | Runs with | Fails when |
|---|---|---|
| `verifyReleaseDependencies` | `./gradlew check` | the release runtime classpath holds an analytics, crash-reporting, advertising, telemetry-export or cloud SDK (X-AC1): Firebase, the measuring, advertising, messaging and telemetry parts of Play services, Google's API clients, Sentry, Bugsnag, Crashlytics, Amplitude, Mixpanel, Segment, AppsFlyer, Adjust, New Relic, the OpenTelemetry exporters, the AWS and Azure SDKs and more (the denylist is `build-logic/.../release/TrackingSdkDenylist.kt`); the failure names the chain of libraries that brought it in. It also fails when part of that classpath does not resolve, naming what it could not check |
| `verifyLicences` | `./gradlew check` | the libraries, fonts and icons and `THIRD-PARTY-NOTICES.md` section 7 disagree ("Licences" below; X-AC3) |
| `verifyReleaseApk` | every `assembleRelease` (it finalizes it) | the release APK is over 40 MB (NFR-03: file size, and download size as `apkanalyzer` estimates it), `zipalign -c -P 16 -v 4` refuses it, or a 64-bit native library has a loadable segment aligned to less than 16 KB (Android's 16 KB page sizes) |

`verifyReleaseApk` stays out of `check` because it needs the R8 build; every gate that builds the release APK (the
definition of done, `make android-check`, CI's build job) runs it. Its numbers are printed and kept in
`app/build/reports/release/verifyReleaseApk.txt`, the list `verifyReleaseDependencies` checked in
`app/build/reports/release/verifyReleaseDependencies.txt`.

## Version N and N+1 (the update test, X-AC7)

A later release must install over an earlier one and keep every request, clip and setting. To test it with one tree,
`-Pphonotrainer.versionCode=<n>` and `-Pphonotrainer.versionName=<name>` replace `app/build.gradle.kts`'s version in
every variant of that build, and `:app:stageReleaseApk` and `:app:stageQaApk` copy the APK to
`app/build/outputs/apk-versions/phonotrainer-<build type>-<versionCode>-<versionName>[-unsigned].apk`, so two runs leave
version N and version N+1 side by side:

```sh
# N, the version app/build.gradle.kts gives; then N+1, the same tree with the next versionCode
./gradlew :app:stageReleaseApk
./gradlew :app:stageReleaseApk -Pphonotrainer.versionCode=2 -Pphonotrainer.versionName=0.1.0-update
```

Both runs sign with the same key: release builds with the key of `keystore.properties` (or of the file
`-Pphonotrainer.keystoreProperties` names, for example a throwaway key for an emulator), `qa` builds with this
computer's debug key. Without `keystore.properties` the release APKs are unsigned and cannot be installed.

**On the managed emulator, automated** (`:qasmoke`'s `UpdateInPlaceTest`, under the GMD lock): version N is the `qa`
APK the managed device is given, version N+1 travels in the test APK; the test skips the Welcome and Connect's first
run, chooses the "Color-vision friendly" palette and shares a link that waits on the unpaired phone, installs N+1 with
`pm install -r`, and checks that the install was an update and that the app opens on Home with the palette and the
waiting request still there.

```sh
./gradlew :app:stageQaApk -Pphonotrainer.versionCode=2 -Pphonotrainer.versionName=0.1.0-update
python3 scripts/device-qa/gmd_lock.py -- ./gradlew :qasmoke:pixel9Api36QaAndroidTest \
  -Pphonotrainer.updateApk=app/build/outputs/apk-versions/phonotrainer-qa-2-0.1.0-update.apk \
  -Pandroid.testInstrumentationRunnerArguments.class=com.mapineda48.phonotrainer.qasmoke.UpdateInPlaceTest
```

Do not pass `-Pphonotrainer.versionCode` to the second command: it would make version N the same as N+1. Without
`-Pphonotrainer.updateApk` the runner leaves the test out (`notClass`), so a plain `:qasmoke` run is unchanged.

**With downloaded clips, on an emulator and on the test phone** (QA, work-plan WP-25; on the phone only release-signed
builds, with the release key):
1. Build N and N+1 as above (`stageReleaseApk`), and check that both carry the same certificate:
   `apksigner verify --print-certs <APK>` prints the same SHA-256 digest for both.
2. Install N (`adb install <N APK>`), pair it with a computer (on an emulator, the host-side fake computer of
   `scripts/device-qa/host_computer.py`), let at least two clips download, change a setting (for example Settings >
   Colors), and leave at least one request waiting: stop the computer (on the phone, turn its phone access off), then
   share something. On an emulator that may be a link; on the phone it is a local test file, never a link (QA sends
   no link to the real computer, spec 8.7 and NFR-14). Write down the Library's clips, the Requests list and the
   setting.
3. Install N+1 over it: `adb install -r <N+1 APK>`. `adb shell dumpsys package com.mapineda48.phonotrainer` shows
   the new `versionCode` and an unchanged `firstInstallTime`.
4. Open the app: it opens on Home without the Welcome, the Library lists the same clips and plays one without a new
   download, the Requests list has the waiting request, and the setting is as it was left. Start the computer again
   (on the phone, phone access on): the waiting request is sent.

## Plain HTTP to your computer, and how cleartext is confined

In version 1 the phone talks to the PhonoTrainer server over plain HTTP on the home Wi-Fi (the server has no TLS):
someone on the same Wi-Fi can read the clips, links and recordings that cross it. This is an accepted, documented risk
(spec 11.6; [`SECURITY.md`, "Transport risk"](SECURITY.md#transport-risk-accepted-for-version-1)). TLS with the
computer's certificate pinned at pairing is designed for a later version and not implemented
([`SECURITY.md`, "Version 2"](SECURITY.md#version-2-encrypted-and-authenticated-transport-design-not-implemented)).

An Android network security configuration can only name hosts known at build time, and the computer's address is known
only at run time and must never be committed. So:

- the network security configuration (`app/src/main/res/xml/network_security_config.xml`) permits cleartext in its
  base configuration and names no address: **the platform setting alone would allow cleartext to any host**;
- the app enforces the restriction in code: its single shared HTTP client (built only in `:core:network`, and also used
  by media playback and image loading) refuses any cleartext request whose host is not the paired computer's current
  address, or, before pairing, the one address in a private or link-local range (10/8, 172.16/12, 192.168/16,
  169.254/16) being checked or paired; every other cleartext request fails before any byte is sent (architecture 5.2,
  X-AC6). Addresses are IPv4 literals and the client resolves no host name. The hygiene check refuses an HTTP client
  constructed anywhere else.

**Turning phone access off and revoking phones.** On the computer, `phonotrainer phone off` (or starting the server
with `--no-phone-access`) closes the phone API, and `phonotrainer phone status` shows the state and the paired phones
([root README, "Phone access (Android client)"](../README.md#phone-access-android-client)).
`phonotrainer phone revoke <device-id-prefix or name>` revokes one phone, whose credential stops working at its next
request, and `phonotrainer phone revoke --all` revokes every phone
([`docs/server-contract.md` 2.2](docs/server-contract.md#22-phonotrainer-phone-terminal-only-device-management-s-04)).
On the phone: Settings > Your computer > "Forget this computer…".

## Tests at a glance

- **Unit tests** (`src/test`) run on the JVM; Android modules use Robolectric (sdk 35). Fakes of every domain and
  network interface live in `:core:testing-jvm`, Android test helpers (the accessibility audit, Compose rules) in
  `:core:testing`.
- **End-to-end tests** (`app/src/androidTest/.../e2e/`) run the real app on the managed emulator with real
  repositories over one global set of test seams (`e2e/di/`): a fake PhonoTrainer computer per test (`FakeComputer`,
  reached over the loopback network and by a fake discovery; the address policy is the release one widened by
  `127.0.0.1` alone), a scripted network, in-memory databases, a clock tests move (`e2e/support/TestTime`), and a
  test WorkManager whose work runs when `e2e/support/WorkDriver` releases it. `e2e/support/TestSeeder` seeds the fake
  computer and brings the clips to the phone through the real stack. Each area has its own robot under `e2e/<area>/`,
  behind the façade `e2e/PhonoRobot`.
- **`:qasmoke`** drives the unmodified `qa` APK from outside with UiAutomator: no test code runs inside the minified
  app, so it proves the R8 rules the way a release would exercise them. It runs against the host-side fake computer
  (`scripts/device-qa/host_computer.py`: the real server code with synthetic analyses and a downloader that refuses
  every link, on throwaway directories), which its test task starts on this computer and stops when the build ends
  (the convention plugin `phonotrainer.android.test.hostcomputer`): the tests pair through the address
  `10.0.2.2:<port>`, sync the seeded clip, play its feed, follow a link request to the computer's refusal, share a
  synthetic WAV from the test APK's own provider and follow it through its analysis back onto the phone, and run
  server-contract 12's sequence on another upload: cancel, re-run, cancel, delete, forget the computer. The task needs
  Python with the repository's virtual environment (`python` on Windows, `python3` elsewhere, or
  `-Pphonotrainer.python=<interpreter>`; `host_computer.py` finds `.venv` in this checkout or in the main checkout of
  its worktrees, or takes `PHONOTRAINER_PYTHON`). The tests ask a small harness on the host (`10.0.2.2:<another
  port>`, passed as the instrumentation argument `hostComputer`, with how long to wait for its answers as
  `hostComputerTimeoutMs`) for the address, for a fresh pairing code each (so no code is ever written to a file or to
  the log), for the fake computer's job count (a deletion reaching it) and for its count of paired phones (the forget's
  unpair reaching it). The fake computer starts as soon as the task reads that address, while the emulator boots, and a
  fake computer whose build died without stopping it stops by itself when its input pipe closes.
- **`:baselineprofile`** drives two builds derived from `qa` the same way: `nonMinifiedQa` to record the Baseline
  Profile that `app/src/main/generated/baselineProfiles/` commits (`profileinstaller` installs it with a sideloaded
  APK), `benchmarkQa` to measure cold start, the feed and the lesson with Macrobenchmark, against twenty clips
  synced from the host-side fake computer. Its device tasks start that fake computer the way `:qasmoke`'s do (the
  convention plugin `phonotrainer.android.baselineprofile`, with build-logic's `HostComputerSetup.BASELINE_PROFILE`:
  twenty finished clips, analyses of 0.2 s). Regenerate the profile when the start-up path changes (a new screen or
  library on it).
- **Device QA** (`scripts/device-qa/`) drives an emulator or the test phone with `adb` for what automated tests cannot
  do; it touches only this app and restores every setting it changes.

## Licences

The app redistributes the libraries compiled into it and its bundled fonts and icons; `THIRD-PARTY-NOTICES.md`
section 7 lists every one, and `./gradlew check` fails when the list and the build disagree (`verifyLicences`). When a
dependency changes, the failure names each library to add or remove and gives the row to paste into section 7.2. A
library with a licence outside Apache-2.0, MIT, BSD-2-Clause, BSD-3-Clause and OFL-1.1 fails the build. Every new
dependency is a deliberate change of `gradle/libs.versions.toml`.

## Repository hygiene

The repository is public. `python3 scripts/hygiene/check_repo.py` (from `android/`; `python` on Windows) refuses
addresses, serials, tokens, keys, home paths and personal data, ignored source files, and non-English text, and
compares the release manifest with `SECURITY.md`; `python3 scripts/hygiene/check_ownership.py` checks a change against
the file ownership of the work plan. See `scripts/README.md`.
