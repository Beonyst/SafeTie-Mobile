<a id="russian"></a>

**Русский** · [English](#english)

# Участие в SafeTie Mobile

Принимаем сообщения об ошибках и запросы на слияние на русском и английском языках. Соблюдайте [правила общения](CODE_OF_CONDUCT.md#russian).

## Как сообщить о проблеме

Сначала проверьте [существующие задачи](https://github.com/Beonyst/SafeTie-Mobile/issues). Для обычной ошибки укажите версию, окружение, минимальные шаги воспроизведения, ожидаемый и фактический результат. Используйте тестовые профили и удалите личные данные из журналов. Если подозреваете уязвимость, до любой публикации прочитайте [правила безопасности](SECURITY.md#russian).

## Сборка и проверка из корня репозитория

Используйте PowerShell 7, JDK 17, Android SDK Platform 36.1, Build Tools 36.0.0, NDK r27c и стабильную версию Rust с Clippy. Задайте `JAVA_HOME`, `ANDROID_HOME` и `ANDROID_NDK_HOME` по [инструкции в README](README.md#russian).

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
cargo fetch --locked
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
./test-jni.ps1
./build.ps1
```

Тест JNI использует каналы межпроцессного взаимодействия. Отдельно укажите результаты проверки Bluetooth на реальных устройствах. Не добавляйте разрешение `INTERNET` в манифест.

## Как предложить изменение

Создайте ветку от `main`. Посвятите запрос на слияние одной задаче и по возможности добавьте регрессионные тесты. Перечислите выполненные проверки и укажите, что осталось непроверенным. Если меняете форматы QR-кодов, UUID или протокол Bluetooth, опишите совместимость с [SafeTie Desktop](https://github.com/Beonyst/SafeTie-Desktop) и способ её проверки.

---

<a id="english"></a>

[Русский](#russian) · **English**

# Contributing to SafeTie Mobile

Reports and pull requests in English or Russian are welcome. Follow the [code of conduct](CODE_OF_CONDUCT.md#english).

## Report a problem

Check [existing issues](https://github.com/Beonyst/SafeTie-Mobile/issues) first. For an ordinary bug, include the version, environment, minimal steps and expected and actual results. Use test profiles and redact logs. For suspected vulnerabilities, follow [SECURITY.md](SECURITY.md#english) before posting anything publicly.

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
