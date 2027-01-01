plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "dz.kwadro.ferrodeck"
    compileSdk = 35
    defaultConfig {
        applicationId = "dz.kwadro.ferrodeck"
        minSdk = 30
        targetSdk = 35
        versionCode = 2
        versionName = "0.1.1"
        ndk { abiFilters += "arm64-v8a" }
    }
    // The builder's own debug key: no secrets here, but updates install only over an APK signed with the same key.
    buildTypes { release { signingConfig = signingConfigs["debug"] } }
    // The libraries are built and stripped by build.sh, which puts them here.
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("native-libs"))
    packaging.jniLibs {
        // proot and the native tools are programs, so they must exist as files on the phone.
        useLegacyPackaging = true
        keepDebugSymbols += "**/*.so"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}
