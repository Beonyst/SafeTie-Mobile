# SafeTie для Android

[![Latest release](https://img.shields.io/github/v/release/Beonyst/SafeTie-Mobile)](https://github.com/Beonyst/SafeTie-Mobile/releases/latest)
![Platform](https://img.shields.io/badge/platform-Android%208%2B-167D87)
![Status](https://img.shields.io/badge/status-experimental-B45309)

<a id="russian"></a>

**Русский** · [English](#english)

[Участие в проекте](CONTRIBUTING.md#russian) · [Правила общения](CODE_OF_CONDUCT.md#russian) · [Безопасность](SECURITY.md#russian) · [Лицензия MITNC-1.0](LICENSE.md#russian)

Отдельное мобильное приложение для Android 8.0+ (API 26), ARM64 и x86‑64. Тестовая сборка без разрешения INTERNET. Пока используйте тестовые данные.

## Структура

- `android/` содержит нативный Java-интерфейс Android, выбор изображений, управление жизненным циклом и RFCOMM. QR можно сканировать камерой или импортировать из файла.
- `crates/mobile` связывает интерфейс и Rust по JNI. Для экспортируемого символа используется узкое исключение для атрибута no_mangle. Самостоятельного разыменования указателей нет. Основные крейты запрещают unsafe.
- `crates/{crypto,identity,protocol-btp,storage,sync,transport-api}` входят в этот репозиторий. Соседний проект Desktop для сборки не требуется. При изменении форматов QR, UUID и BTP обновляйте обе реализации согласованно.
- Хранилище redb в приватном каталоге noBackupFilesDir. Argon2id и XChaCha20-Poly1305 защищают значения. Заголовки и размеры видимы. Закрытие профиля сбрасывает черновики, при включённой автоблокировке уход в фон блокирует профиль, кроме вызова системного выбора файлов. Экспортированные изображения остаются в месте сохранения.
- Гибридное установление ключа X25519 + ML-KEM-768 и подписи ML-DSA-44. Сеанс имеет эфемерные ключи. Для отложенной доставки используются долговременные ключи адресата. Их компрометация ставит под угрозу старые конверты. Очередь до 4096 чанков, текст до 4096 байтов, срок хранения семь дней. Истёкшие записи удаляются при следующей обработке очереди.

## Вход, оформление и групповые чаты в 0.5.11

- **Пароль.** Нажмите на значок глаза, чтобы показать или скрыть пароль в любом из двух полей. Для нового профиля нужно не менее 12 символов. Сначала приложение проверяет длину, затем совпадение паролей. Старые пароли продолжают работать.
- **Поворот экрана.** Введённый текст и положение курсора сохраняются. Открытый профиль остаётся доступным. Автоблокировка при сворачивании работает как прежде.
- **Биометрия.** Перед запросом подтверждения приложение скрывает клавиатуру. Заголовок системного окна стал короче.
- **Оформление.** В разделе «Профиль» → «Оформление» нажмите «Акцент». В списке отмечен текущий цвет. Выберите мятный или синий. После смены цвета появится уведомление о перезапуске приложения.
- **Групповые чаты.** Введите название длиной до 80 символов и выберите от 2 до 5 контактов. Если что-то нужно исправить, подсказка появится прямо в форме.

## Аватар в чате в 0.5.10

В личном чате рядом с именем собеседника отображается его аватар. Если фотографии нет, видна первая буква имени. Нажмите на аватар или имя, чтобы открыть карточку. При следующем прямом обмене фотография в шапке обновится, даже если новых сообщений нет.

## Карточки контактов в 0.5.9

Для просмотра откройте личный чат и нажмите на имя вверху. Карточка показывает последнее полученное описание и аватар, даже когда собеседник вне зоны Bluetooth. Если карточка была открыта во время обмена, откройте её заново.

Для публикации откройте «Профиль», отметьте «Показывать аватар и описание моим контактам» и нажмите «Сохранить профиль». Изначально показ выключен, в том числе после обновления с 0.5.8. Данные получают все ваши контакты с поддержкой функции при следующем прямом зашифрованном обмене после знакомства. Через посредников карточки не передаются.

Чтобы скрыть профиль, снимите флажок и сохраните изменения. При следующем прямом обмене приложение собеседника очистит карточку. Пока обмен не состоялся, прежняя копия остаётся доступной. Удаление контакта очищает его карточку на вашем устройстве и не отзывает ваши данные на чужом. Сохранённые отдельно копии отозвать невозможно.

## Реакции и профиль в 0.5.8

Обновите оба устройства. В личном или групповом чате удерживайте сообщение или вложение, затем выберите 🔥, ❤️, 😱, 🤯 или 💔. На компьютере удерживайте левую кнопку мыши полсекунды. Повторный выбор снимает реакцию. На одно сообщение каждый участник может поставить до двух разных реакций. На старых сообщениях без идентификатора меню недоступно.

Реакции передаются при обычном обмене Bluetooth и занимают место в очереди. Каждое изменение содержит полный набор реакций автора и порядковый номер. Получатель проверяет подпись, участие в беседе и лимит, затем учитывает последнее состояние. Истечение срока сообщения скрывает и его реакции.

В разделе «Профиль» можно сохранить описание до 160 символов и выбрать JPEG или PNG до 8 МиБ. Приложение вырезает квадрат из центра фотографии и сохраняет миниатюру до 192 × 192 пикселей. Выбор или удаление аватара также сохраняет текущее описание. Данные хранятся локально в зашифрованной базе, не входят в QR и передаются контактам только при включённом показе.

## Порядок сообщений в 0.5.7

SafeTie сохраняет порядок новых сообщений и вложений каждого отправителя в чате, даже если они пришли вразнобой. Для этого обновите оба устройства. У старых сообщений нет порядкового номера, поэтому восстановить их исходную последовательность нельзя.

## Обмен после больших вложений в 0.5.6

Обновите оба устройства. Список из 4096 конвертов передаётся по 128 записей за страницу. После приёма всех страниц устройство может передать ответы и квитанции. Сохранённые сообщения в очереди участвуют в следующем обмене до истечения их срока.

## Чаты и файлы в SafeTie 0.5.0

Обновите всех участников до 0.5.0. В списке диалогов нажмите «Создать чат», введите название и отметьте от двух до пяти контактов. Каждый участник должен заранее добавить остальных, чтобы принимать и отправлять сообщения всей группе. Нажмите на имя в шапке переписки, чтобы увидеть отпечаток контакта или список участников.

Группа имеет фиксированный состав. Для каждого участника формируется отдельная зашифрованная копия. «Доставлено» означает, что подтверждения пришли от всех адресатов для всех частей сообщения. Группа видна, пока в истории есть её сообщения. После семи дней без сообщений она исчезает вместе с историей.

В личной и групповой переписке можно отправить файл до 1 МиБ. Нажмите «Файл» в Windows или «+» у поля ввода на Android. При обрыве связи недостающие части запрашиваются при следующей встрече. «Сохранить файл» доступно после сборки и проверки хеша. Файлы занимают место в общей очереди из 4096 конвертов. При нехватке места отправка отклоняется целиком.

## Обновление чата в 0.5.2

При получении и отправке текста Android передаёт Rust версии строк текущего снимка. Неизменившиеся строки возвращаются как индексы, включая готовые вложения. Если история только пополнилась, интерфейс обрабатывает добавленный хвост. При изменении статусов или удалении просроченных сообщений он повторно использует сохранившиеся элементы. Rust читает историю целиком один раз за сеанс. После успешной транзакции он загружает из базы только новые и изменённые строки, удаляет истёкшие записи из кэша и пересобирает только затронутые сообщения. Сравнение версий в памяти по-прежнему зависит от числа записей.

Для проверки откройте длинный чат, прокрутите вверх, выделите часть черновика и примите сообщение. Проверьте позицию чтения, выделение и клавиатуру. У нижнего края новое сообщение должно появиться автоматически. Повторите с квитанцией, файлом и сообщением из другого диалога.

## Уведомления в 0.5.3

Каждый личный и групповой чат получает отдельное уведомление без имени и текста. Нажатие открывает нужный диалог, при заблокированном профиле сначала потребуется войти. Уведомление снимается, когда виден конец переписки, в том числе при открытии из списка диалогов. Если вы читаете более ранние сообщения, прокрутите вниз. Уведомления других чатов и индикатор фонового обмена остаются.

## Вход по биометрии

После входа по паролю откройте «Профиль» → «Включить вход по биометрии» и подтвердите действие. На Android 8 доступен отпечаток пальца. Начиная с Android 9 используется системное окно биометрии. Для распознавания лица нужен датчик, которому Android разрешает криптографические операции. SafeTie не получает отпечатки или изображения лица.

Android Keystore защищает отдельную копию ключа профиля. При каждом использовании требуется подтверждение. Если после изменения биометрии вход перестал работать, войдите по паролю, отключите биометрию в профиле и включите её снова. Восстановление фонового обмена имеет отдельный ключ и может работать без подтверждения. Для исключения автоматического открытия базы отключите восстановление.

## Фоновая работа на Android

После входа разрешите доступ к ближайшим устройствам и уведомлениям. Приложение запускает службу Bluetooth с постоянным уведомлением. Служба продолжает обмен при сворачивании и удалении окна из списка недавних приложений, пока Android сохраняет процесс. В профиле отдельно включается «Восстанавливать обмен после перезапуска». Эта настройка по умолчанию выключена. При включении приложение сохраняет ключ хранилища в зашифрованном виде под защитой Android Keystore. Это позволяет службе открывать базу без пароля после перезапуска процесса, обновления и загрузки телефона после разблокировки. Для входа в интерфейс нужен пароль или подключённая биометрия. Выход из профиля или отключение фонового обмена удаляет доступ для восстановления.

После принудительной остановки в настройках Android потребуется ручной запуск. При очистке данных удаляется и сам профиль. Автоматический перезапуск зависит от ограничений прошивки и доступности Bluetooth.

В разделе «Профиль» доступны следующие настройки.

- «Фоновый обмен по Bluetooth» включён по умолчанию. Выключите его, чтобы обмен шёл только при открытом окне.
- «Блокировать при сворачивании» закрывает доступ к интерфейсу. При работающей службе ключи остаются в памяти процесса. «Выйти из профиля» останавливает службу и закрывает хранилище.
- «Настроить уведомления» открывает настройки Android. Каналы новых сообщений и фонового обмена разделены. Текст сообщения и имя отправителя скрыты.
- «Значок приложения» меняет значок в меню приложений независимо от цветовой схемы. Обновление зависит от лаунчера.

Для сканирования откройте «Добавить» → «Сканировать камерой». Поместите весь QR в рамку и нажмите «Снять QR-код». После захвата кадра телефон можно убрать. Распознавание выполняется в памяти без записи фото. При ошибке нажмите «Снять ещё раз».

## Доставка

- «В очереди» — сообщение сохранено на устройстве.
- «Отправлено» — приложение записало сообщение в канал связи с контактом. Это может быть посредник.
- «Доставлено» — вернулась подписанная квитанция от устройства адресата. Она подтверждает сохранение сообщения. Подтверждение может прийти при следующем обмене или через посредника.
- «Нет подтверждения» — старая запись без сведений об отправке.

Для квитанций обновите оба устройства до 0.3.2. Уже полученные до обновления сообщения не создают квитанции задним числом. Квитанции зашифрованы, занимают место в общей очереди и истекают вместе с сообщением.

После закрытия приложения отправителя доставку может продолжить общий контакт, если он уже сохранил копию и успеет встретиться с адресатом до истечения срока. Если копия осталась только у отправителя, для передачи нужна работающая служба или открытый профиль.

## Знакомство и автоматическая доставка

Тестовая сборка Android использует пакет `org.safetie.preview`. При совпадении подписи установите обновление поверх предыдущей версии, сохранив профиль.

1. Включите Bluetooth, откройте приложения и разрешите доступ к ближайшим устройствам. Android до версии 12 также требует разрешение на местоположение для поиска. Предварительное сопряжение в настройках не требуется.
2. На одном телефоне откройте «Профиль» → «Мой QR и код встречи». Разрешите видимость на две минуты. Показывайте код только при личной встрече. Для связи с Windows код показывает телефон.
3. На другом устройстве откройте отдельную вкладку «Добавить», отсканируйте QR камерой, выберите изображение или введите 24 символа кода. Сверьте имя и отпечаток и выберите телефон из списка найденных. QR остаётся действительным для последующих открытых окон знакомства, поэтому не публикуйте его. Экспорт на Android создаёт изображение PNG.
4. После успешного обмена карточки сохранятся с обеих сторон. Инициатор запоминает адрес в зашифрованном хранилище и автоматически обходит контакты с известными адресами. Если был импортирован только файл, связь нужно закончить при встрече. Для контактов из предыдущей версии один раз повторите знакомство по коду.
5. Нажмите «Отправить». Обмен с доступными соседями идёт автоматически при открытых профилях или работающей службе. При отсутствии адресата очередь передаётся через общие контакты с настроенными маршрутами. Для проверки A → B → C познакомьте A с C заранее, затем проведите встречи A с B и B с C. Ретранслятор хранит шифротекст. Квитанций прочтения нет.

### Устройства и ограничения

- Android использует RFCOMM без обязательного системного сопряжения. Радиосоединение устанавливается на время встречи. BTP проверяет подписи и подтверждает гибридный ключ. Объявление общей службы SafeTie наблюдаемо. На отдельных устройствах возможны системные запросы и ограничения драйверов.
- Android принимает соединения и сам инициирует обмен. Windows работает как клиент Android через WinRT. Windows ↔ Windows отсутствует. Linux BLE L2CAP использует отдельный транспорт.
- При удалении профиля удаляются ключи, очередь и локальная переписка. Экспортированные PNG и данные на других устройствах остаются. Изменять имя после создания пока нельзя, оно связано с отпечатком карточки.
- Программный обмен проверен через JNI. Физическое обнаружение и обмен на разных радиомодулях ещё требуют проверки.

## Сборка на Windows

Нужны PowerShell 7, JDK 17, Android SDK Platform 36.1, Build Tools 36.0.0, NDK r27c и стабильный Rust с Cargo. Задайте JAVA_HOME, ANDROID_HOME и ANDROID_NDK_HOME, последний должен указывать на каталог с toolchains. Команды выполняются из корня мобильного репозитория.

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
cargo fetch --locked
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
./test-jni.ps1
./build.ps1
```

Сборка использует Android SDK напрямую через javac, aapt2, D8, zipalign и apksigner. Результат — `build/SafeTie-0.5.11.apk`. Ключ для разработки генерируется в каталоге сборки Cargo под именем SafeTie-preview-test.jks, не предназначен для публикации. Для обновления установленного APK без потери данных потребуется тот же ключ. Установка тестовой версии с другим ключом поверх старой не поддерживается. Не удаляйте приложение при наличии важных данных. Для выпуска используйте собственную постоянную подпись и управление ключами вне репозитория.

Тест `test-jni.ps1` запускает два JVM-процесса, каждый с собственным профилем. Он имитирует закрытие сокета, неполное чтение и ошибку записи перед повторным обменом, проверяет импорт QR, совпадение UUID, рукопожатие, полнодуплексные колбэки JNI и доставку в обе стороны по каналам процессов. В предыдущей версии на Android-эмуляторе x86‑64 проверены запуск, создание профиля и показ QR. Аппаратное соединение не проверено.

---

## English

[Русский](#russian) · **English**

[Contributing](CONTRIBUTING.md#english) · [Code of conduct](CODE_OF_CONDUCT.md#english) · [Security](SECURITY.md#english) · [MITNC-1.0 License](LICENSE.md#english)

**SafeTie for Android** is a standalone app for Android 8.0 and later (API 26+) on ARM64 and x86-64. The test build requests no `INTERNET` permission. Use test data only for now.

## Project structure

- `android/` contains the native Java interface, image picker, Android lifecycle handling, and RFCOMM support. You can scan QR codes with the camera or import them from files.
- `crates/mobile` connects the interface to Rust through JNI. Exported symbols use a narrow exception for the `no_mangle` attribute. The code never dereferences raw pointers directly. Core crates forbid `unsafe`.
- This repository includes `crates/{crypto,identity,protocol-btp,storage,sync,transport-api}`. You can build the app independently of the Desktop project. Keep both implementations in sync when changing QR, UUID, or BTP formats.
- The redb database lives in the app’s private `noBackupFilesDir`. Argon2id and XChaCha20-Poly1305 protect record values. Headers and sizes remain visible. Closing your profile clears drafts. With auto-lock enabled, moving the app to the background locks your profile, except when opening the system file picker. Exported images remain wherever you saved them.
- SafeTie combines X25519 and ML-KEM-768 for key establishment and uses ML-DSA-44 signatures. Each session has ephemeral keys. Delayed delivery uses the recipient’s long-term keys. Compromising those keys puts older envelopes at risk. The queue holds up to 4,096 chunks, and each message can contain up to 4,096 bytes of text. Entries expire after seven days. SafeTie removes expired entries the next time it processes the queue.

## Sign-in, appearance, and group chat updates in 0.5.11

- **Passwords.** Tap the eye icon in either field to show or hide your password. New profiles require at least 12 characters. The app checks the length first, then checks whether the passwords match. Existing passwords still work.
- **Screen rotation.** Rotating your phone preserves the text you entered and the cursor position. Your profile stays open. Auto-lock still works when you switch to another app.
- **Biometrics.** The app hides the keyboard before requesting authentication. The system prompt now has a shorter title.
- **Appearance.** Go to **Profile → Appearance → Accent** to choose mint or blue. The list marks the current color. After you select a different color, the app displays a notice about restarting.
- **Group chats.** Enter a name of up to 80 characters and select 2 to 5 contacts. If anything needs correcting, a message appears directly in the form.

## Avatars in chat headers in 0.5.10

In a direct chat, the other person’s avatar appears next to their name. If there’s no photo, you’ll see their first initial. Select the avatar or name to open the contact card. The photo updates at the next direct exchange, even if neither of you sends a message.

## Contact cards in 0.5.9

Open a direct chat and select the name at the top. The card shows the last bio and avatar you received, even when the person is out of Bluetooth range. If the card was open during an exchange, reopen it to see the changes.

To share your profile, go to **Profile**, select **Show my avatar and bio to my contacts**, and choose **Save profile**. Sharing is off by default, including after an upgrade from 0.5.8. Each contact with a compatible version receives your profile during your next direct encrypted exchange after you connect for the first time. Relays never forward profile cards.

To hide your profile, clear the checkbox and save. Each contact’s app clears your shared details at the next direct exchange. Until then, the previous copy remains available. Removing a contact clears their card from your device. Your data stays on their device. You cannot revoke copies they saved separately.

## Reactions and profiles in 0.5.8

Update both devices. In a direct or group chat, press and hold a message or attachment, then choose 🔥, ❤️, 😱, 🤯, or 💔. On a computer, hold the left mouse button for half a second. Choose the same reaction again to remove it. Each person can add up to two different reactions per message. Older messages without an ID have no reaction menu.

Reactions travel during regular Bluetooth exchanges and take up queue space. Each update contains the sender’s complete set of reactions for that message and a sequence number. The recipient checks the signature, conversation membership, and reaction limit, then applies the latest update. Reactions disappear when the message expires.

In **Profile**, enter a bio of up to 160 characters and choose a JPEG or PNG of up to 8 MiB. SafeTie crops a square from the center and saves a thumbnail of up to 192 × 192 pixels. Choosing or removing an avatar also saves your current bio. SafeTie stores these details in the encrypted local database, excludes them from the QR code, and sends them to contacts only when sharing is enabled.

## Message order in 0.5.7

Update both devices to preserve the order of each sender’s new messages and attachments, even when they arrive out of order. Older messages have no sequence numbers, so SafeTie cannot reconstruct their original order.

## Sync after large attachments in 0.5.6

Update both devices. SafeTie sends an inventory of up to 4,096 envelopes in pages of 128 entries. After receiving all pages, the device can send replies and receipts. Queued messages remain available for subsequent exchanges until they expire.

## Group chats and files in 0.5.0

Everyone needs version 0.5.0 or later. In the conversation list, select **Create chat**, enter a name, and choose two to five contacts. Each participant must first add everyone else to send messages to and receive messages from the entire group. Select the name in the chat header to see a contact’s fingerprint or the group’s member list.

Group membership is fixed. SafeTie encrypts a separate copy for each recipient. **Delivered** means that every recipient has acknowledged every part of the message. A group stays visible while its messages remain in local history. After seven days without messages, the group disappears along with that history.

You can send files of up to 1 MiB in direct and group chats. Select **File** on Windows or **+** next to the message field on Android. If the connection drops, SafeTie requests missing parts at the next encounter. **Save file** becomes available after SafeTie assembles the file and verifies its hash. Files share the queue’s 4,096 envelope slots. If there isn’t enough room, SafeTie rejects the entire transfer.

## Chat updates in 0.5.2

When sending or receiving text, Android passes the row versions from the current snapshot to Rust. Rust returns indexes for unchanged rows, including completed attachments. If new messages were simply appended, the interface processes only those additions. When statuses change or messages expire, the interface reuses the remaining views. Rust reads the full history once per session. After a successful transaction, it fetches only new and changed rows, removes expired entries from the cache, and reassembles only affected messages. The cost of comparing versions in memory still depends on the number of records.

To test this, open a long conversation, scroll up, select part of a draft, and receive a message. Check that the reading position, selection, and keyboard state remain intact. When you are at the bottom, new messages should appear automatically. Repeat the test with a delivery receipt, a file, and a message from another conversation.

## Notifications in 0.5.3

Each direct or group chat has a separate notification that hides the sender’s name and message text. Tap it to open the conversation. If your profile is locked, sign in first. The notification clears when the end of the conversation is visible, including when you open it from the chat list. If you’re reading earlier messages, scroll down. Other chat notifications and the background sync indicator stay visible.

## Biometric sign-in

After signing in with your password, open **Profile → Enable biometric sign-in** and confirm. Android 8 supports fingerprints. Android 9 and later use the system biometric prompt. Face recognition requires a sensor that Android authorizes for cryptographic operations. SafeTie never receives fingerprints or facial images.

Android Keystore protects a separate copy of the profile key and requires confirmation for each use. If sign-in stops working after you change your enrolled biometrics, sign in with your password, disable biometric sign-in in **Profile**, and enable it again. Background sync recovery uses a separate key and can run without confirmation. Disable recovery to prevent the database from opening automatically.

## Running in the background on Android

After signing in, grant permission to access nearby devices and display notifications. The app starts a Bluetooth service with a persistent notification. Sync continues when you minimize the app or swipe it out of the recent apps list, as long as Android keeps the process alive.

**Restore sync after restart** is a separate setting in **Profile**, off by default. When enabled, SafeTie stores an encrypted copy of the storage key protected by Android Keystore. The service can then reopen the database without a password after a process restart, an app update, or a reboot once you unlock the phone. Opening the interface still requires your password or configured biometrics. Signing out or disabling background sync removes recovery access.

If you force-stop the app in Android settings, launch it manually to restart it. Clearing app data also deletes the profile. Automatic restart depends on device firmware restrictions and Bluetooth availability.

In **Profile**, you can adjust the following settings.

- **Background Bluetooth sync** is on by default. Turn it off to sync only while the app window is open.
- **Lock when minimized** blocks access to the interface. Keys remain in process memory while the service runs. **Sign out of profile** stops the service and closes storage.
- **Notification settings** opens Android settings. New messages and background sync have separate channels. Notifications hide the sender’s name and message text.
- **App icon** changes the launcher icon independently of the color scheme. The launcher determines when the change appears.

To scan a code, go to **Add → Scan with camera**. Fit the entire QR code inside the frame and tap **Capture QR code**. You can move the phone away once the frame is captured. SafeTie decodes the image in memory without saving a photo. If recognition fails, tap **Capture again**.

## Delivery status

- **Queued** means the device has saved the message locally.
- **Sent** means SafeTie has written the message to a connection with a contact. That contact may be a relay.
- **Delivered** means the recipient’s device has returned a signed receipt confirming that it saved the message. The receipt may arrive during a later exchange or through a relay.
- **No confirmation** marks a legacy entry with no sending status.

Receipts require version 0.3.2 or later on both devices. Messages received before the upgrade do not generate receipts retroactively. Receipts are encrypted, use space in the shared queue, and expire with the message.

A mutual contact can continue delivery after the sender closes the app if that contact already has a copy and meets the recipient before it expires. If the sender holds the only copy, delivery requires the sender’s background service to be running or their profile to be open.

## Adding contacts and automatic delivery

The Android test build uses the package name `org.safetie.preview`. If the signing certificates match, install the update over the previous version to keep your profile.

1. Turn on Bluetooth, open both apps, and grant access to nearby devices. Android versions earlier than 12 also require location permission for discovery. You can skip pairing in system settings.
2. On one phone, open **Profile → My QR and meeting code**. Allow the phone to be discoverable for two minutes. Show the code only in person. When connecting to Windows, the phone displays the code.
3. On the other device, open the **Add** tab. Scan the QR code with the camera, choose an image, or enter the 24-character code. Verify the name and fingerprint, then select the phone from the discovery list. The QR code remains valid for future discovery windows, so keep it private. Android exports it as a PNG.
4. After a successful exchange, both devices save each other’s cards. The initiating device stores the address in encrypted storage and automatically tries contacts with known addresses. If you only imported a file, finish connecting in person. For contacts from the previous version, repeat the code exchange once.
5. Select **Send**. Nearby devices exchange data automatically while their profiles are open or the background service is running. If the recipient is unavailable, mutual contacts with configured routes can forward queued messages. To test A → B → C, introduce A and C first, then bring A and B together, followed by B and C. The relay stores ciphertext. SafeTie has no read receipts.

### Device support and limitations

- Android uses RFCOMM and can connect without system pairing. The radio link lasts for the encounter. BTP verifies signatures and confirms the hybrid key. Nearby observers can detect the shared SafeTie service advertisement. Some devices may display system prompts or impose driver restrictions.
- Android can initiate and accept connections. Windows uses WinRT to connect as a client to Android. Direct Windows-to-Windows connections are unsupported. Linux uses a separate BLE L2CAP transport.
- Deleting a profile removes its keys, queue, and local history. Exported PNGs and data on other devices remain. You cannot change your name after profile creation because it is bound to the card fingerprint.
- Software tests cover exchanges over JNI. Discovery and transfers across different physical Bluetooth radios still need testing.

## Building on Windows

Install PowerShell 7, JDK 17, Android SDK Platform 36.1, Build Tools 36.0.0, NDK r27c, and stable Rust with Cargo. Set `JAVA_HOME`, `ANDROID_HOME`, and `ANDROID_NDK_HOME`. The last variable must point to the directory containing `toolchains`. Run these commands from the mobile repository root.

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
cargo fetch --locked
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
./test-jni.ps1
./build.ps1
```

The build uses the Android SDK directly through javac, aapt2, D8, zipalign, and apksigner. The output is `build/SafeTie-0.5.11.apk`. The build generates a development signing key named `SafeTie-preview-test.jks` in the Cargo build directory. Use it for testing only. An in-place update that preserves your data requires the same signing key. Android cannot install a test build signed with a different key over the existing installation. **Do not uninstall the app if it contains important data.** For releases, use a permanent signing key that you manage outside the repository.

The `test-jni.ps1` script starts two JVM processes with separate profiles. It simulates a closed socket, an incomplete read, and a write failure before retrying the exchange. It checks QR import, matching UUIDs, the handshake, full-duplex JNI callbacks, and delivery in both directions through process pipes. An earlier version was tested on an x86-64 Android emulator for startup, profile creation, and QR display. Connections between physical devices remain untested.
