import org.cyclonedx.gradle.CyclonedxDirectTask

// AGP 9 compiles Kotlin itself ("built-in Kotlin"); no separate Kotlin plugin.
plugins {
    id("com.android.application")
}

// The licence SBOM lists what ships inside the app: the release runtime classpath.
// Test-only tools (JUnit) are not in the APK and are not in this SBOM.
tasks.named<CyclonedxDirectTask>("cyclonedxDirectBom") {
    includeConfigs = listOf("releaseRuntimeClasspath")
}

android {
    namespace = "io.github.martinmontero.usbridge"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.martinmontero.usbridge"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    val camerax = "1.7.0"
    implementation("androidx.camera:camera-core:$camerax")
    implementation("androidx.camera:camera-camera2:$camerax")
    implementation("androidx.camera:camera-lifecycle:$camerax")
    implementation("androidx.camera:camera-view:$camerax")
    implementation("androidx.activity:activity:1.10.1")
    // QR decoding for pairing (Apache-2.0).
    implementation("com.google.zxing:core:3.5.4")

    // Test-only, never shipped: JUnit 4 runs Android local unit tests (EPL-1.0).
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}

// Name every test and whether it ran or was skipped, so CI logs show the live test ran.
tasks.withType<Test>().configureEach {
    testLogging { events("passed", "skipped", "failed") }
}
