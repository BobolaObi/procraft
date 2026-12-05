pluginManagement {
    // ProCraft Pocket's build logic (the plugin procraft.pocket.build), with Pocket's modules below
    if (providers.gradleProperty("procraft.pocket").orNull == "true") {
        includeBuild("../pocket/android/build-logic")
    }
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

@Suppress("UnstableApiUsage")
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "ProCraft"
include(":app")
// ProCraft Pocket, the phone app, all in ../pocket: the core as a library, the phone interface (a
// library an app can host) and the thin app hosting it. Built only with -Pprocraft.pocket=true, so
// the tablet app's builds (:app, which uses none of them) stay as they were.
if (providers.gradleProperty("procraft.pocket").orNull == "true") {
    for ((name, dir) in listOf("pocket-core" to "core", "pocket-ui" to "ui", "pocket-app" to "app")) {
        include(":$name")
        project(":$name").projectDir = file("../pocket/android/$dir")
    }
}
