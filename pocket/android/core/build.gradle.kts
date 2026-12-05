import java.util.Properties
import procraft.build.AppVersion
import procraft.build.CargoNdkBuild
import procraft.build.SharedSources
import procraft.build.UniffiBindgen

plugins {
    alias(libs.plugins.android.library)
    id("procraft.pocket.build")
}

// The Rust core (the `procraft-core` crate, crates/core) as a library an app builds on:
// libprocraft_core.so, its Kotlin bindings (io.github.artcraftandroid.procraft.core) and the class
// its JNI functions belong to, taken by name from the tablet app (android/app), whose class it stays.
// ProCraft Pocket builds on it; the tablet app still builds its own copy, and can move onto this one.
// Pocket's version: ../version.properties, or -Ppocket.version / -Ppocket.versionCode
val pocketVersions = Properties().apply { file("../version.properties").reader().use { load(it) } }
fun pocketProperty(name: String): String? = providers.gradleProperty(name).orNull ?: pocketVersions.getProperty(name)
val cargoWorkspaceDir: File = rootDir.parentFile
val rustAbis: List<String> =
    providers.gradleProperty("procraft.abis").getOrElse("arm64-v8a,x86_64").split(',').map { it.trim() }.filter { it.isNotEmpty() }
val minApi = 26
// the version the library names in the log and About: the hosting app's (Pocket's for now)
val hostVersion: String = requireNotNull(pocketProperty("pocket.version"))
val cargoExecutable: String = AppVersion.cargoExecutable(providers.environmentVariable("CARGO").orNull)

/** The tablet app's sources this module compiles too (under android/app/src/main/java). */
val sharedFromApp = listOf(
    // the JNI functions the core exports name this class
    "io/github/artcraftandroid/procraft/canvas/NativeWindows.kt",
)

android {
    namespace = "io.github.artcraftandroid.procraft.shared"
    compileSdk = 37
    ndkVersion = "29.0.14206865"

    defaultConfig {
        minSdk = minApi
        ndk { abiFilters.addAll(rustAbis) }
        consumerProguardFiles("consumer-rules.pro")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val cargoBuild = tasks.register<CargoNdkBuild>("cargoBuild$name") {
            group = "rust"
            description = "Builds libprocraft_core.so for $rustAbis"
            cargo.set(cargoExecutable)
            workspaceDir.set(cargoWorkspaceDir.absolutePath)
            ndkDir.set(androidComponents.sdkComponents.ndkDirectory.map { it.asFile.absolutePath })
            abis.set(rustAbis)
            apiLevel.set(minApi)
            appVersion.set(hostVersion)
            // cargo knows what changed
            outputs.upToDateWhen { false }
        }
        val bindgen = tasks.register<UniffiBindgen>("uniffiBindgen$name") {
            group = "rust"
            description = "Generates the Kotlin bindings of libprocraft_core.so"
            cargo.set(cargoExecutable)
            workspaceDir.set(cargoWorkspaceDir.absolutePath)
            library.set(cargoBuild.flatMap { it.outputDir.file("${rustAbis.first()}/libprocraft_core.so") })
        }
        val shared = tasks.register<SharedSources>("sharedSources$name") {
            description = "Copies the tablet app's sources the core needs"
            from.set(rootProject.layout.projectDirectory.dir("app/src/main/java"))
            files.set(sharedFromApp)
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoBuild) { it.outputDir }
        variant.sources.java?.addGeneratedSourceDirectory(bindgen) { it.outputDir }
        variant.sources.java?.addGeneratedSourceDirectory(shared) { it.outputDir }
    }
}

dependencies {
    // UniFFI's Kotlin bindings call the Rust library through JNA
    api(libs.jna) { artifact { type = "aar" } }
}
