$ErrorActionPreference="Stop"
Set-Location $PSScriptRoot
$targetDir=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{"$PSScriptRoot\target"}
cargo build --locked -p safetie-mobile
if($LASTEXITCODE){throw "Cargo build failed"}
New-Item -ItemType Directory -Force build/host-test|Out-Null
& "$env:JAVA_HOME\bin\javac.exe" -encoding UTF-8 -d build/host-test tests/Bridge.java
if($LASTEXITCODE){throw "javac failed"}
& "$env:JAVA_HOME\bin\java.exe" "-Djava.library.path=$targetDir\debug" -cp build/host-test org.safetie.app.Bridge
if($LASTEXITCODE){throw "JNI exchange failed"}

