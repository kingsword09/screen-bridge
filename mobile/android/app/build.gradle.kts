import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The app's own version (version.properties next to settings.gradle.kts), released with
// android-v* tags independently of the desktop apps. versionCode = major * 10000 + minor * 100
// + patch: it only ever grows, as Android requires of an update.
val appVersion: Triple<Int, Int, Int> = run {
    val file = rootProject.file("version.properties")
    val props = Properties().apply { file.inputStream().use { load(it) } }
    val name = props.getProperty("versionName")?.trim() ?: throw GradleException("$file: no versionName")
    val (major, minor, patch) = Regex("(\\d{1,4})\\.(\\d{1,2})\\.(\\d{1,2})").matchEntire(name)?.destructured
        ?: throw GradleException("$file: versionName must be major.minor.patch, minor and patch below 100: $name")
    Triple(major.toInt(), minor.toInt(), patch.toInt())
}

// Release key: Android only installs an update signed with the same key as the installed
// app, so every release has to be signed with this one key (the debug key differs per
// machine). From the environment (CI, the ANDROID_KEYSTORE* secrets), else keystore.properties
// next to settings.gradle.kts, else ~/screenbridge-android-release.properties (where the key was
// made); without it the release APK is left unsigned instead of being signed with a debug key.
val releaseKey = run {
    val props = Properties()
    listOf(rootProject.file("keystore.properties"), File(System.getProperty("user.home"), "screenbridge-android-release.properties"))
        .firstOrNull { it.isFile }?.inputStream()?.use { props.load(it) }
    fun value(env: String, prop: String, legacyEnv: String? = null) =
        System.getenv(env)?.takeIf { it.isNotBlank() }
            ?: legacyEnv?.let { System.getenv(it)?.takeIf(String::isNotBlank) }
            ?: props.getProperty(prop)
    val file = value("SCREENBRIDGE_ANDROID_KEYSTORE", "storeFile", "UULAN_ANDROID_KEYSTORE")
    file?.let {
        mapOf(
            "storeFile" to it,
            "storePassword" to value("SCREENBRIDGE_ANDROID_KEYSTORE_PASSWORD", "storePassword", "UULAN_ANDROID_KEYSTORE_PASSWORD"),
            "keyAlias" to value("SCREENBRIDGE_ANDROID_KEY_ALIAS", "keyAlias", "UULAN_ANDROID_KEY_ALIAS"),
            "keyPassword" to value("SCREENBRIDGE_ANDROID_KEY_PASSWORD", "keyPassword", "UULAN_ANDROID_KEY_PASSWORD"),
        )
    }
}

android {
    namespace = "io.github.kingsword09.screenbridge"
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    defaultConfig {
        // The app's identity on devices and in stores: it can never change once published.
        // Keep this stable for Android updates: it matches the iOS bundle identifier.
        applicationId = "io.github.kingsword09.screenbridge"
        minSdk = 26
        targetSdk = 35
        versionCode = appVersion.first * 10000 + appVersion.second * 100 + appVersion.third
        val nightlySha = (System.getenv("SCREENBRIDGE_NIGHTLY_SHA") ?: System.getenv("UULAN_NIGHTLY_SHA"))
            ?.trim()?.takeIf { it.isNotEmpty() }
        versionName = buildString {
            append("${appVersion.first}.${appVersion.second}.${appVersion.third}")
            if (nightlySha != null) append("-nightly ($nightlySha)")
        }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    flavorDimensions += "role"
    productFlavors {
        create("controller") {
            dimension = "role"
            // Preserve the existing application identity and signing lineage for controller updates.
            applicationId = "io.github.kingsword09.screenbridge"
        }
        create("agent") {
            dimension = "role"
            // Install the explicitly authorized screen-sharing edition alongside the controller.
            minSdk = 29
            applicationIdSuffix = ".agent"
            versionNameSuffix = "-agent"
        }
    }

    signingConfigs {
        if (releaseKey != null) {
            create("release") {
                storeFile = rootProject.file(releaseKey.getValue("storeFile")!!)
                storePassword = releaseKey["storePassword"]
                keyAlias = releaseKey["keyAlias"]
                keyPassword = releaseKey["keyPassword"]
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            signingConfig = if (releaseKey != null) signingConfigs.getByName("release") else null
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.kotlinx.coroutines.android)

    implementation(libs.miuix.ui)
    implementation(libs.miuix.preference)
    implementation(libs.miuix.icons.symbol)

    testImplementation(libs.junit)
    testImplementation(libs.org.json)
}

// Pin resolved versions for debug/test and signed release variants. The checked-in lockfile
// is generated from the same configurations used by build-android.sh and android.yml releases.
dependencyLocking {
    lockAllConfigurations()
}
