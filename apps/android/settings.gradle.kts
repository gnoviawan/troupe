// The module list is fixed so parallel units never edit this file: add code inside an
// existing module instead of adding a module.
pluginManagement {
    includeBuild("build-logic")
    repositories {
        google()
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

rootProject.name = "troupe-android"

include(
    ":app",
    ":core:model",
    ":core:net",
    ":core:data",
    ":core:design",
    ":feature:hosts",
    ":feature:projects",
    ":feature:chat",
    ":feature:settings",
)
