# Android SDK + NDK build without a Gradle download.
param([switch]$SkipRust, [string]$Platform="android-36.1", [string]$Tools="36.0.0")
$ErrorActionPreference="Stop"
Set-Location $PSScriptRoot
function Invoke-Checked([string]$Tool, [string[]]$Arguments) {
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Tool failed ($LASTEXITCODE)" }
}
$sdk=$env:ANDROID_HOME
$bt="$sdk\build-tools\$Tools"
$platformJar="$sdk\platforms\$Platform\android.jar"
$jdk="$env:JAVA_HOME\bin"
$targetDir=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{"$PSScriptRoot\target"}
$build="$PSScriptRoot\build"
$work="$build\$([Guid]::NewGuid().ToString('N'))"
$classes="$work\classes"
New-Item -ItemType Directory -Force $classes,"$work\gen","$work\dex" | Out-Null
$initialFlags=$env:RUSTFLAGS
try {
    foreach ($arch in "aarch64","x86_64") {
        $target="$arch-linux-android"
        $abi=if($arch -eq "aarch64"){"arm64-v8a"}else{"x86_64"}
        if (!$SkipRust) {
            $clang="$env:ANDROID_NDK_HOME\toolchains\llvm\prebuilt\windows-x86_64\bin\clang.exe"
            Set-Item "env:CARGO_TARGET_$($arch.ToUpperInvariant())_LINUX_ANDROID_LINKER" $clang
            $env:RUSTFLAGS="-D warnings -C link-arg=--target=${target}26 -C link-arg=-Wl,-z,max-page-size=16384"
            Invoke-Checked "cargo" @("build","--locked","--release","--target",$target,"-p","safetie-mobile")
        }
        New-Item -ItemType Directory -Force "$work\lib\$abi" | Out-Null
        Copy-Item "$targetDir\$target\release\libsafetie_mobile.so" "$work\lib\$abi"
    }
} finally { $env:RUSTFLAGS=$initialFlags }
Invoke-Checked "$bt\aapt2.exe" @("compile","--dir","android\res","-o","$work\res.zip")
Invoke-Checked "$bt\aapt2.exe" @("link","--rename-manifest-package","org.safetie.preview","-I",$platformJar,"--manifest","android\AndroidManifest.xml","--java","$work\gen","-o","$work\raw.apk","$work\res.zip")
$sources=(Get-ChildItem "android\java","$work\gen" -Recurse -Filter *.java).FullName
Invoke-Checked "$jdk\javac.exe" (@("-encoding","UTF-8","-source","8","-target","8","-bootclasspath","$bt\core-lambda-stubs.jar;$platformJar","-d",$classes)+$sources)
Invoke-Checked "$jdk\jar.exe" @("-J-Djava.io.tmpdir=$work","cf","$work\code.jar","-C",$classes,".")
Invoke-Checked "$jdk\java.exe" @("-cp","$bt\lib\d8.jar","com.android.tools.r8.D8","--release","--lib",$platformJar,"--min-api","26","--output","$work\dex","$work\code.jar")
Invoke-Checked "$jdk\jar.exe" @("-J-Djava.io.tmpdir=$work","uf","$work\raw.apk","-C","$work\dex","classes.dex","-C",$work,"lib")
Invoke-Checked "$bt\zipalign.exe" @("-P","16","4","$work\raw.apk","$work\aligned.apk")
$key="$targetDir\SafeTie-preview-test.jks"
if (!(Test-Path -LiteralPath $key)){
    Invoke-Checked "$jdk\keytool.exe" @("-genkeypair","-keystore",$key,"-keyalg","RSA","-keysize","3072","-alias","safetie","-validity","3650","-storepass","android","-keypass","android","-dname","CN=SafeTie Test Build")
}
$apk="$build\SafeTie-0.5.10.apk"
Invoke-Checked "$jdk\java.exe" @("-jar","$bt\lib\apksigner.jar","sign","--ks",$key,"--ks-pass","pass:android","--out",$apk,"$work\aligned.apk")
Invoke-Checked "$jdk\java.exe" @("-jar","$bt\lib\apksigner.jar","verify","--verbose",$apk)
Get-Item $apk
