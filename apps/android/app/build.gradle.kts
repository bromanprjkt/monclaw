plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
}

android {
    namespace = "ai.monclaw.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "ai.monclaw.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
    }

    buildTypes {
        release {
            // Scaffolding: minify mati sampai aturan keep teruji di
            // perangkat; nyalakan + uji sebelum rilis Play Store.
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.appcompat)
    // WebSocket klien gateway (protokol v4, lihat GatewayProtocol).
    implementation(libs.okhttp)
    testImplementation(libs.junit)
    // org.json asli untuk unit test JVM (stub android.jar melempar).
    testImplementation(libs.org.json)
}
