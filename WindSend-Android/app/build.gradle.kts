import com.doraemon.windsend.releaseconfig.AndroidVersionResolver
import com.doraemon.windsend.releaseconfig.ReleaseSigningResolution
import com.doraemon.windsend.releaseconfig.ReleaseSigningResolver
import org.gradle.api.GradleException
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.testing.Test
import org.gradle.process.CommandLineArgumentProvider
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import java.io.File
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

fun loadOptionalProperties(propsFile: File): Map<String, String> {
    if (!propsFile.isFile) return emptyMap()
    return Properties().apply {
        propsFile.inputStream().use(::load)
    }.entries.associate { (k, v) -> k.toString() to v.toString() }
}

val resolvedVersion = AndroidVersionResolver.resolve(
    gradleVersionName = providers.gradleProperty(AndroidVersionResolver.GRADLE_PROP_VERSION_NAME).orNull,
    gradleVersionCode = providers.gradleProperty(AndroidVersionResolver.GRADLE_PROP_VERSION_CODE).orNull,
    env = System.getenv(),
    versionProperties = loadOptionalProperties(rootProject.file("version.properties")),
)

val keyPropertiesFile = file("key.properties")
// Explicit opt-in for installing R8-minified release builds on local devices/emulators when no
// release keystore is configured; default CI `assembleRelease` remains unsigned if unconfigured.
val signReleaseWithDebug = providers.gradleProperty(ReleaseSigningResolver.GRADLE_PROP_SIGN_WITH_DEBUG)
    .map { it.equals("true", ignoreCase = true) }
    .orElse(false)
    .get()
val requireReleaseSigning = providers.gradleProperty(ReleaseSigningResolver.GRADLE_PROP_REQUIRE_SIGNING)
    .map { it.equals("true", ignoreCase = true) }
    .orElse(
        providers.environmentVariable(ReleaseSigningResolver.ENV_REQUIRE_SIGNING)
            .map { it.equals("true", ignoreCase = true) }
            .orElse(false),
    )
    .get()
val releaseSigning = ReleaseSigningResolver.resolve(
    requireReleaseSigning = requireReleaseSigning,
    signReleaseWithDebug = signReleaseWithDebug,
    keyPropertiesPresent = keyPropertiesFile.isFile,
    keyProperties = loadOptionalProperties(keyPropertiesFile),
    env = System.getenv(),
    storeFileExists = { file(it).isFile },
)

val lensRust = rootProject.file("../rust")
val hostOutput = layout.buildDirectory.dir("generated/lumalink/host")

abstract class BuildLumaLinkProtocol : Exec() {
    @get:OutputDirectory
    abstract val jniOutput: DirectoryProperty
}

// AGP owns the generated directory and wires the matching JNI merge task.
androidComponents.onVariants { variant ->
    val name = variant.name.replaceFirstChar { it.uppercase() }
    val protocol = tasks.register<BuildLumaLinkProtocol>("build${name}LumaLinkProtocol") {
        workingDir(lensRust)
        environment("CARGO_NDK_PLATFORM", "26")
        if (gradle.startParameter.isOffline) environment("CARGO_NET_OFFLINE", "true")
        executable = "cargo"
        args("ndk", "-t", "arm64-v8a", "-t", "armeabi-v7a", "-t", "x86", "-t", "x86_64")
        val destination = jniOutput
        argumentProviders.add(CommandLineArgumentProvider {
            listOf("-o", destination.get().asFile.absolutePath, "build", "--locked", "--release", "-p", "lumalink-android")
        })
        inputs.files(lensRust.resolve("Cargo.toml"), lensRust.resolve("Cargo.lock"))
        inputs.dir(lensRust.resolve("lumalink-android"))
    }
    variant.sources.jniLibs?.addGeneratedSourceDirectory(protocol, BuildLumaLinkProtocol::jniOutput)
}

// JVM unit tests run a host library. They cannot load Android shared objects.
val buildHostProtocol = tasks.register<Exec>("buildHostLumaLinkProtocol") {
    workingDir(lensRust)
    if (gradle.startParameter.isOffline) environment("CARGO_NET_OFFLINE", "true")
    commandLine(
        "cargo", "build", "--locked", "-p", "lumalink-android",
        "--target-dir", hostOutput.get().asFile.absolutePath,
    )
}
tasks.withType<Test>().configureEach {
    dependsOn(buildHostProtocol)
    systemProperty("java.library.path", hostOutput.get().dir("debug").asFile.absolutePath)
}

android {
    namespace = "com.doraemon.windsend"
    compileSdk = 36

    defaultConfig {
        // Fresh package ID so native Kotlin builds coexist cleanly alongside Flutter's com.doraemon.wind_send.
        applicationId = "cn.lumadesk.windsend"
        // API 26 gives native java.time, adaptive icons, and notification channels without desugaring,
        // while still supporting Android 10+ devices. X25519 is handled cross-version in :core:protocol.
        minSdk = 26
        targetSdk = 36
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        versionCode = resolvedVersion.versionCode
        versionName = resolvedVersion.versionName
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    bundle {
        language {
            // Keep EN + ZH string tables bundled so in-app language switching works offline.
            enableSplit = false
        }
    }

    lint {
        // Keep lint explicit via `./gradlew lint`; Windows cache cleanup can hit transient locks during release packaging.
        checkReleaseBuilds = false
    }

    signingConfigs {
        if (releaseSigning is ReleaseSigningResolution.Configured) {
            create("release") {
                storeFile = file(releaseSigning.storeFilePath)
                storePassword = releaseSigning.storePassword
                keyAlias = releaseSigning.keyAlias
                keyPassword = releaseSigning.keyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = when (releaseSigning) {
                is ReleaseSigningResolution.Configured -> signingConfigs.getByName("release")
                ReleaseSigningResolution.DebugFallback -> signingConfigs.getByName("debug")
                ReleaseSigningResolution.Unsigned,
                is ReleaseSigningResolution.Invalid,
                -> null
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

// Validate release signing only when a release packaging task runs so debug/unit-test loops
// are never blocked by missing or incomplete release credentials.
val releaseSigningFailureMessage = (releaseSigning as? ReleaseSigningResolution.Invalid)?.reason
val verifyReleaseSigning = tasks.register("verifyReleaseSigning") {
    group = "verification"
    description = "Fails fast when release signing is incomplete, missing, or required."
    doLast {
        if (releaseSigningFailureMessage != null) {
            throw GradleException(releaseSigningFailureMessage)
        }
    }
}
tasks.configureEach {
    if (name == "preReleaseBuild" || name == "assembleRelease" || name == "bundleRelease" || name == "packageRelease") {
        dependsOn(verifyReleaseSigning)
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(project(":core:diagnostics"))
    implementation(project(":core:protocol"))

    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.core.splashscreen)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.kotlinx.serialization.json)

    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.material3)

    debugImplementation(libs.androidx.compose.ui.tooling)

    testImplementation(testFixtures(project(":core:protocol")))
    testImplementation(libs.junit4)
    testImplementation(libs.kotlinx.coroutines.test)

    androidTestImplementation(testFixtures(project(":core:protocol")))
    androidTestImplementation(libs.androidx.test.core)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.junit4)
}
