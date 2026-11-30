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
        versionCode = 1
        versionName = "0.1"
    }
    buildTypes { debug { applicationIdSuffix = ".native" } }
    buildFeatures { compose = true }
}

dependencies {
    implementation(project(":core"))
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.foundation:foundation:1.10.5")
    implementation("androidx.compose.ui:ui:1.10.5")
}
