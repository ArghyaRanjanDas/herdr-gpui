plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
}

kotlin {
    jvmToolchain(21)
}

dependencies {
    api(project(":core-model"))
    api(project(":core-tunnel"))
    implementation(libs.okhttp)
    implementation(libs.bouncycastle.prov)
    testImplementation(libs.junit)
}
