param(
    [switch]$SkipApk,
    [switch]$SkipRust
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$CoreDir = Join-Path $RepoRoot "android-core"
$AndroidDir = Join-Path $RepoRoot "android"
$JniLibs = Join-Path $AndroidDir "app\src\main\jniLibs"

$SdkRoot = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
$NdkRoot = if ($env:NDK_HOME) {
    $env:NDK_HOME
} else {
    Get-ChildItem (Join-Path $SdkRoot "ndk") -Directory | Sort-Object Name -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $NdkRoot -or -not (Test-Path $NdkRoot)) {
    throw "Android NDK not found under $SdkRoot\ndk"
}
$LlvmBin = Join-Path $NdkRoot "toolchains\llvm\prebuilt\windows-x86_64\bin"
$JavaHome = if ($env:JAVA_HOME) { $env:JAVA_HOME } else { "C:\Program Files\Android\Android Studio\jbr" }

Write-Host "SDK : $SdkRoot"
Write-Host "NDK : $NdkRoot"
Write-Host "JAVA: $JavaHome"

if (-not $SkipRust) {
    Push-Location $CoreDir
    try {
        Write-Host "`n==> Running host unit tests for android-core..."
        cargo test
        if ($LASTEXITCODE -ne 0) { throw "android-core tests failed" }

        # Build arm64-v8a with 16 KB ELF alignment (mandatory for Pixel 7 Pro / Android 15-16)
        Write-Host "`n==> Building libnyades_pulse_android.so (arm64-v8a, 16 KB aligned)..."
        $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $LlvmBin "aarch64-linux-android26-clang.cmd"
        $env:RUSTFLAGS = "-C link-arg=-Wl,-z,max-page-size=16384"
        cargo build --release --target aarch64-linux-android
        if ($LASTEXITCODE -ne 0) { throw "arm64-v8a Rust build failed" }

        $arm64Out = Join-Path $JniLibs "arm64-v8a"
        New-Item -ItemType Directory -Force -Path $arm64Out | Out-Null
        Copy-Item -Force (Join-Path $CoreDir "target\aarch64-linux-android\release\libnyades_pulse_android.so") (Join-Path $arm64Out "libnyades_pulse_android.so")

        # Verify 16 KB ELF LOAD segment alignment
        $readelf = Join-Path $LlvmBin "llvm-readelf.exe"
        if (Test-Path $readelf) {
            $elfInfo = & $readelf -l (Join-Path $arm64Out "libnyades_pulse_android.so") | Select-String "LOAD"
            Write-Host "ELF LOAD segments (arm64-v8a):"
            $elfInfo | ForEach-Object { Write-Host "  $_" }
        }

        # Build x86_64 for local Android Emulator verification
        Write-Host "`n==> Building libnyades_pulse_android.so (x86_64)..."
        $env:CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER = Join-Path $LlvmBin "x86_64-linux-android26-clang.cmd"
        $env:RUSTFLAGS = "-C link-arg=-Wl,-z,max-page-size=16384"
        cargo build --release --target x86_64-linux-android
        if ($LASTEXITCODE -ne 0) { throw "x86_64 Rust build failed" }

        $x64Out = Join-Path $JniLibs "x86_64"
        New-Item -ItemType Directory -Force -Path $x64Out | Out-Null
        Copy-Item -Force (Join-Path $CoreDir "target\x86_64-linux-android\release\libnyades_pulse_android.so") (Join-Path $x64Out "libnyades_pulse_android.so")
    } finally {
        Remove-Item Env:\RUSTFLAGS -ErrorAction SilentlyContinue
        Pop-Location
    }
}

if (-not $SkipApk) {
    $GradleBat = Get-ChildItem (Join-Path $env:USERPROFILE ".gradle\wrapper\dists") -Recurse -Filter "gradle.bat" -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
    if (-not $GradleBat) {
        throw "gradle.bat not found in user Gradle cache"
    }
    $env:ANDROID_HOME = $SdkRoot
    $env:JAVA_HOME = $JavaHome
    Push-Location $AndroidDir
    try {
        Write-Host "`n==> Building Android APK via Gradle ($GradleBat)..."
        & $GradleBat assembleDebug assembleRelease --no-daemon
        if ($LASTEXITCODE -ne 0) { throw "Gradle APK build failed" }
    } finally {
        Pop-Location
    }
    $distDir = Join-Path $RepoRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    $relApk = Join-Path $AndroidDir "app\build\outputs\apk\release\app-release.apk"
    $debugApk = Join-Path $AndroidDir "app\build\outputs\apk\debug\app-debug.apk"
    if (Test-Path $relApk) {
        Copy-Item -Force $relApk (Join-Path $distDir "Nyades-Pulse-Android.apk")
        Write-Host "`nRelease APK ready: $(Join-Path $distDir 'Nyades-Pulse-Android.apk')"
    } elseif (Test-Path $debugApk) {
        Copy-Item -Force $debugApk (Join-Path $distDir "Nyades-Pulse-Android.apk")
        Write-Host "`nDebug APK ready: $(Join-Path $distDir 'Nyades-Pulse-Android.apk')"
    }
}
