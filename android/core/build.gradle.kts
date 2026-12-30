plugins {
    id("com.android.library")
}

android {
    namespace = "chat.gryt.core"
    compileSdk = 36
    ndkVersion = "27.1.12297006"
    defaultConfig {
        minSdk = 26
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        consumerProguardFiles("consumer-rules.pro")
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    api("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
    implementation("com.google.android.gms:play-services-auth-blockstore:16.4.0")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("junit:junit:4.13.2")
}

val cargoBuild by tasks.registering(Exec::class) {
    commandLine("../build-native.sh")
    doFirst { environment("ANDROID_NDK_HOME", androidComponents.sdkComponents.ndkDirectory.get().asFile.path) }
}
tasks.named("preBuild") { dependsOn(cargoBuild) }
