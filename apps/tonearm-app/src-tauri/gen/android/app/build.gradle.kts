import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// Keep the JNI namespace unchanged when installing alongside a signed release.
val tvTest = providers.environmentVariable("TONEARM_TV_TEST").orNull == "1"

android {
    compileSdk = 37
    namespace = "com.tonearm.player"
    defaultConfig {
        externalNativeBuild.cmake.arguments("-DANDROID_STL=c++_shared")
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.tonearm.player"
        minSdk = 24
        targetSdk = 37
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // The Tauri Android Studio sub-build can rewrite tauri.properties
        // between assembling the APK and bundling the AAB.
        versionCode = providers.environmentVariable("TONEARM_ANDROID_VERSION_CODE")
            .orElse(tauriProperties.getProperty("tauri.android.versionCode", "1")).get().toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    // Cargo already strips release builds. Preserve its exact output so the
    // signing step can reject a debug library from a concurrent Tauri build.
    packaging.jniLibs.keepDebugSymbols.add("**/libtonearm_app_lib.so")
    if (tvTest) sourceSets.getByName("release").res.srcDir("src/tvTest/res")
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
        }
        getByName("release") {
            if (tvTest) {
                signingConfig = signingConfigs.getByName("debug")
                versionNameSuffix = "-tvtest"
            }
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
        prefab = true
    }
    externalNativeBuild.cmake {
        path = file("src/main/cpp/CMakeLists.txt")
        version = "4.1.2"
    }
}

androidComponents {
    // Tauri rewrites the build type's application ID suffix during a build.
    if (tvTest) onVariants(selector().withBuildType("release")) { variant ->
        variant.applicationId.set("com.tonearm.player.tvtest")
    }
    onVariants(selector().withBuildType("debug")) { variant ->
        variant.packaging.jniLibs.keepDebugSymbols.add("**/*.so")
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

// The JVM verifier must match the companion crate selected by Cargo.
val cargoLock = providers.fileContents(layout.projectDirectory.file("../../../../../../Cargo.lock")).asText
val verifierVersion = Regex("""name = "rustls-platform-verifier-android"\s+version = "([^"]+)"""")
    .find(cargoLock.get())?.groupValues?.get(1) ?: error("Android verifier missing from Cargo.lock")
repositories {
    exclusiveContent {
        forRepository {
            maven { url = uri("https://raw.githubusercontent.com/rustls/rustls-platform-verifier/maven-archive/android-release-support/maven/") }
        }
        filter { includeModule("org.rustls", "rustls-platform-verifier") }
    }
}

dependencies {
    val cameraVersion = "1.7.0"
    implementation("androidx.camera:camera-camera2:$cameraVersion")
    implementation("androidx.camera:camera-lifecycle:$cameraVersion")
    implementation("androidx.camera:camera-view:$cameraVersion")
    implementation("com.google.oboe:oboe:1.11.2")
    implementation("org.rustls:rustls-platform-verifier:$verifierVersion")
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
