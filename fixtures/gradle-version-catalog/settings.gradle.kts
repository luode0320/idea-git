dependencyResolutionManagement {
    repositories { mavenCentral() }
    versionCatalogs {
        create("testLibs") { from(files("gradle/test.versions.toml")) }
    }
}

rootProject.name = "gitidea-fixture-version-catalog"

includeBuild("build-logic")
include(":app", ":groovy-lib")
