plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "chat.gryt.app"
    compileSdk = 36
    defaultConfig {
        applicationId = "chat.gryt.mobile"
        minSdk = 26
        targetSdk = 36
        versionCode = (findProperty("gryt.versionCode") as String?)?.toInt() ?: 1
        versionName = findProperty("gryt.versionName") as String? ?: "0.1"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    buildTypes { debug { applicationIdSuffix = ".native" } }
    buildFeatures { compose = true }
    // The desktop app's emoji pictures, read straight out of the APK.
    sourceSets["main"].assets.srcDir("../../crates/gryt-desktop/assets/emoji")
    androidResources { noCompress += "pack" }
}

dependencies {
    implementation("androidx.window:window:1.5.0")
    testImplementation("junit:junit:4.13.2")
    implementation(project(":core"))
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.foundation:foundation:1.10.5")
    implementation("androidx.compose.ui:ui:1.10.5")
    implementation("androidx.camera:camera-camera2:1.7.0")
    implementation("androidx.camera:camera-lifecycle:1.7.0")
    implementation("androidx.camera:camera-view:1.7.0")
    implementation("com.google.mlkit:barcode-scanning:17.3.0")
    implementation("com.google.firebase:firebase-messaging:26.0.2")
    androidTestImplementation("androidx.test:runner:1.6.2")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("junit:junit:4.13.2")
}
