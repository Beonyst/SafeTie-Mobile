# Contributing to SafeTie Mobile

Reports and pull requests in English or Russian are welcome. Follow the [code of conduct](CODE_OF_CONDUCT.md).

## Report a problem

Check [existing issues](https://github.com/Beonyst/SafeTie-Mobile/issues) first. For an ordinary bug, include the version, environment, minimal steps and expected and actual results. Use test profiles and redact logs. For suspected vulnerabilities, follow [SECURITY.md](SECURITY.md) before posting anything publicly.

## Build and check from the repository root

Use PowerShell 7, JDK 17, Android SDK Platform 36.1, Build Tools 36.0.0, NDK r27c and stable Rust with Clippy. Set `JAVA_HOME`, `ANDROID_HOME` and `ANDROID_NDK_HOME` as described in the [README](README.md#english).

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
cargo fetch --locked
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
./test-jni.ps1
./build.ps1
```

The JNI test uses process pipes. Report physical Bluetooth testing separately. Keep the manifest free of the INTERNET permission.

## Submit a change

Branch from `main`, keep the pull request focused and include regression tests where practical. List the checks you ran and any gaps. For changes to QR formats, UUIDs or the Bluetooth protocol, describe compatibility with [SafeTie Desktop](https://github.com/Beonyst/SafeTie-Desktop) and how you tested it.
