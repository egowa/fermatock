# Fermatock

[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md) · 繁體中文

*Fermatock* 在所有語言中都這樣拼寫。韓文讀作 페르마톡，日文讀作 フェルマトック。

讓你輕鬆開始的 Windows 專注計時器。開啟後按 <kbd>Space</kbd> 就好，不必先選任務。

<img src="docs/images/zh-TW-tasks.png" width="300" alt="主視窗：25 分鐘專注計時器，下方是簡短的任務清單"> <img src="docs/images/zh-TW-records.png" width="300" alt="紀錄頁面：已完成的專注及其所屬任務"> <img src="docs/images/zh-TW-settings.png" width="300" alt="設定頁面：計時時間和自動開始">

圖片中的任務都是虛構的。

## 功能

- **專注、短休息、長休息。** 預設為 25、5、15 分鐘，完成四次專注後是長休息。這些都可以變更，也可以用 − 和 + 只調整這次的時間。
- **選不選任務都可以。** 點選任務後，專注會記錄到該任務。也可以不選任務直接開始，之後再到紀錄頁面指定。
- **只記錄完整結束的計時。** 中途重設的不會留下紀錄。
- **睡眠時間不計入。** 電腦進入睡眠或關機時，計時會停在當下的位置。
- **不打擾你。** 關閉視窗後，計時器仍會在系統匣執行。也可以讓小巧的浮動計時器一直顯示在其他視窗上方，按右鍵就能開始或暫停。
- **專注時可以擋下通知。** 只在專注進行時開啟 Windows 的「請勿打擾」，暫停或結束後恢復原狀。這是實驗功能，預設關閉。
- **只用鍵盤也能操作。** 標準鍵就能完成所有操作，也可以開啟 Vim 風格的按鍵。
- **淺色和深色主題**，每種模式都能設定自己喜歡的顏色。
- **可以顯示在 Discord 上。** 在設定中開啟後，別人可以在 Discord 上看到你正在專注還是休息，以及剩餘時間。預設關閉。
- **有新版本時會提示。** 只在設定旁邊顯示一個小圓點，而且不會在專注途中出現。可以關閉檢查。
- **五種語言。** 繁體中文、簡體中文、英文、日文和韓文。介面語言依照 Windows 的慣用語言，也可以在設定中選擇。

## 支援的系統

需要 Windows 11（64 位元）。無法安裝在 Windows 10 上，也沒有 Linux 和 macOS 版本。

## 安裝

從[最新版本](https://github.com/egowa/fermatock/releases/latest)下載 `Fermatock-Setup-<版本號碼>.exe` 並執行。它只會安裝在你的帳戶，不需要系統管理員權限。你也可以[從原始碼建置](#從原始碼建置)。

應用程式沒有程式碼簽章，因此可能會出現以下警告：

- **下載時：** 瀏覽器可能會封鎖這個檔案，或提示這個檔案不常被下載。請在瀏覽器的下載清單中選擇保留。
- **執行時：** 可能會出現「Windows 已保護您的電腦」。請選擇**其他資訊**，再選擇**仍要執行**。

如果想在執行前核對檔案，請在 PowerShell 中執行下面的指令，並將結果與發布頁面上的 SHA-256 比較。不區分大小寫。如果兩者不同，請不要執行這個檔案。

```
Get-FileHash "$HOME\Downloads\Fermatock-Setup-*.exe"
```

## 快速鍵

| 操作 | 標準鍵 | Vim |
|---|---|---|
| 開始 · 暫停 · 繼續 | <kbd>Space</kbd> | <kbd>Space</kbd> |
| 重設 | <kbd>Ctrl</kbd>+<kbd>R</kbd> | <kbd>r</kbd> |
| 模式：專注 / 短休息 / 長休息 | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> |
| 切換區域：任務 · 未指定 · 全部紀錄 | <kbd>←</kbd> / <kbd>→</kbd> | <kbd>h</kbd> / <kbd>l</kbd> |
| 選擇項目 | <kbd>↑</kbd> / <kbd>↓</kbd> | <kbd>k</kbd> / <kbd>j</kbd> |
| 執行 · 開啟所選項目 | <kbd>Enter</kbd> | <kbd>Enter</kbd> |
| 新增任務 | <kbd>Ctrl</kbd>+<kbd>N</kbd> | <kbd>o</kbd> |
| 開啟 / 關閉浮動計時器 | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | <kbd>f</kbd> |
| 輸入指令（`:timer 5` 等） | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | <kbd>:</kbd> |
| 查看所有按鍵 | <kbd>F1</kbd> | <kbd>?</kbd> |

所有畫面都可以不用滑鼠操作。左右鍵切換區域，上下鍵選擇項目。在紀錄畫面按 <kbd>Enter</kbd>，可以選擇要指定的任務。在設定中，上下鍵選擇項目，左右鍵調整數值。回答確認提問時，用左右鍵或 <kbd>Tab</kbd> 選擇按鈕後按 <kbd>Enter</kbd>，也可以按 <kbd>Y</kbd>（放棄）或 <kbd>N</kbd>、<kbd>Esc</kbd>（繼續專注）。

Vim 按鍵預設關閉，可以在設定中開啟。標準鍵隨時都能使用。

也可以開啟一個在任何程式中都能開始或暫停計時的快速鍵。預設關閉，一開始的組合是 <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>，可以在設定中變更。

## 你的資料

任務、紀錄和設定只儲存在這台電腦的 `%APPDATA%\Fermatock`。應用程式沒有帳號，也不會收集使用資料，所有功能都可以離線使用。

只有檢查新版本時才會連上網路。應用程式大約每天一次向 GitHub 查詢最新的版本號碼。請求中只有應用程式的名稱，不包含關於你、你的電腦或任務的任何資訊，但和瀏覽其他網站一樣，GitHub 看得到你的 IP 位址。有新版本時，設定旁邊會出現一個小圓點，下載和安裝由你自己進行。在設定中關閉檢查後，應用程式完全不會連上網路。

開啟 Discord 狀態顯示後，應用程式會把專注或休息狀態、完成的專注次數和結束時間交給這台電腦上的 Discord，由 Discord 顯示給看得到你活動狀態的人。不會傳送任務名稱和紀錄。

- `takt.db` 是包含所有內容的 SQLite 檔案（檔名沿用了應用程式以前的名稱）。`backups` 裡有最近三天的副本。
- 要換到另一台電腦，請先結束應用程式，再複製這個資料夾。
- 解除安裝後這個資料夾會保留。如果不需要，請自行刪除。

## 從原始碼建置

需要 Rust（MSVC 工具鏈）和 Visual Studio Build Tools 的 C++ 元件。

```
cargo test
cargo build --release
```

產生的檔案是 `target\release\fermatock.exe`。要製作安裝程式，請安裝 [Inno Setup 6](https://jrsoftware.org/isinfo.php)，然後執行 `ISCC.exe installer\setup.iss`。

應用程式以 Rust 撰寫，介面使用 [Slint](https://slint.dev/) 製作。建置、測試和翻譯的方法請見 [CONTRIBUTING.md](CONTRIBUTING.md)，程式碼結構請見 [docs/architecture.md](docs/architecture.md)（英文）。

## 授權

[MIT](LICENSE)。應用程式使用的函式庫各有自己的授權，列在 [`installer/licenses.txt`](installer/licenses.txt)。

介面依照 Slint 的[免權利金授權](https://slint.dev/legal/royalty-free/)使用 Slint，該授權要求應用程式標明以 Slint 製作。如果你散布修改過的版本，請保留「關於 Fermatock」頁面上的 Slint 標誌。
