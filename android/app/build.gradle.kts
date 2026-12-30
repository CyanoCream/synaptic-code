// Hanya pembungkus: seluruh aplikasinya ada di Rust (android/src) dan dibangun oleh tugas `rust` di bawah.
plugins {
    id("com.android.application")
}

android {
    namespace = "id.synapticai.code"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "id.synapticai.code"
        minSdk = 30
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }
}

// HP biasa memakai arm64-v8a. Untuk emulator di PC Intel/AMD: tambahkan -Pabi=x86_64
val abi = providers.gradleProperty("abi").getOrElse("arm64-v8a")
val ndk = androidComponents.sdkComponents.ndkDirectory
val cargoHome = System.getenv("CARGO_HOME") ?: "${System.getProperty("user.home")}/.cargo"
val exe = if (System.getProperty("os.name").startsWith("Windows")) ".exe" else ""

val rust = tasks.register<Exec>("rust") {
    description = "Membangun bagian Rust menjadi libsynaptic_android.so"
    workingDir = rootDir.parentFile
    environment("CARGO_NDK_PLATFORM", "30")
    doFirst { environment("ANDROID_NDK_HOME", ndk.get().asFile.path) }
    // Selalu versi release: versi debug Rust terlalu lambat untuk menggambar layar di HP.
    commandLine("$cargoHome/bin/cargo$exe", "ndk", "-t", abi, "-o", file("src/main/jniLibs").path, "build", "--release", "--locked", "-p", "synaptic-android")
}

tasks.named("preBuild") { dependsOn(rust) }
