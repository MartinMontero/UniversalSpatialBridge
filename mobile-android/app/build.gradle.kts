import java.net.URI
import java.security.MessageDigest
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
    // MediaPipe memory-maps the model, which needs it stored uncompressed in the APK.
    androidResources {
        noCompress += "tflite"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// MediaPipe's dependency tree brings in checker-compat-qual, a jar of null-checking
// annotations whose POM lists "GPL2 with classpath exception" alongside MIT. Nothing
// reads those annotations at run time, so keep the jar out of the app entirely rather
// than ship it.
configurations.configureEach {
    if (name.endsWith("RuntimeClasspath")) {
        exclude(group = "org.checkerframework", module = "checker-compat-qual")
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
    // On-device cutout: MediaPipe Interactive Segmenter (Apache-2.0).
    implementation("com.google.mediapipe:tasks-vision:0.10.35")

    // Test-only, never shipped: JUnit 4 runs Android local unit tests (EPL-1.0).
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}

// Name every test and whether it ran or was skipped, so CI logs show the live test ran.
tasks.withType<Test>().configureEach {
    testLogging { events("passed", "skipped", "failed") }
}

// The Magic Touch cutout model (Apache-2.0, approved in compliance/model-registry.toml)
// is downloaded at build time and checked against a pinned SHA-256, rather than
// committed: it is a 6 MB binary.
abstract class FetchModel : DefaultTask() {
    @get:Input abstract val url: Property<String>
    @get:Input abstract val sha256: Property<String>
    @get:Input abstract val fileName: Property<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun fetch() {
        val out = outputDir.get().file(fileName.get()).asFile
        fun digest(b: ByteArray) = MessageDigest.getInstance("SHA-256").digest(b).joinToString("") { "%02x".format(it) }
        if (out.exists() && digest(out.readBytes()) == sha256.get()) return
        val bytes = URI(url.get()).toURL().openStream().use { it.readBytes() }
        val got = digest(bytes)
        check(got == sha256.get()) { "${url.get()}: SHA-256 $got, expected ${sha256.get()}" }
        out.parentFile.mkdirs()
        out.writeBytes(bytes)
    }
}

val fetchMagicTouch = tasks.register<FetchModel>("fetchMagicTouch") {
    url = "https://storage.googleapis.com/mediapipe-models/interactive_segmenter/magic_touch/float32/1/magic_touch.tflite"
    sha256 = "e24338a717c1b7ad8d159666677ef400babb7f33b8ad60c4d96db4ecf694cd25"
    fileName = "magic_touch.tflite"
    outputDir = layout.buildDirectory.dir("generated/models")
}

androidComponents {
    onVariants { variant ->
        variant.sources.assets?.addGeneratedSourceDirectory(fetchMagicTouch, FetchModel::outputDir)
    }
}
