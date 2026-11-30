pluginManagement {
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

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "SheprdAndroid"

include(":core-tunnel")
include(":core-model")
include(":core-nearby")
include(":core-relay")
include(":core-terminal")
include(":core-github")
include(":core-voice")
include(":core-fleet-log")
include(":app")
