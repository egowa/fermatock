# Fermatock

[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · 简体中文 · [繁體中文](README.zh-TW.md)

*Fermatock* 在所有语言中都这样拼写。韩语读作 페르마톡，日语读作 フェルマトック。

让你轻松开始的 Windows 专注计时器。打开后按 <kbd>Space</kbd> 就行，不必先选任务。

<img src="docs/images/zh-CN-tasks.png" width="300" alt="主窗口：25 分钟专注计时器，下方是简短的任务列表"> <img src="docs/images/zh-CN-records.png" width="300" alt="记录页面：已完成的专注及其关联的任务"> <img src="docs/images/zh-CN-settings.png" width="300" alt="设置页面：计时时长和自动开始">

图片中的任务都是虚构的。

## 功能

- **专注、短休息、长休息。** 默认为 25、5、15 分钟，完成四次专注后是长休息。这些都可以更改，也可以用 − 和 + 只调整本次的时长。
- **选不选任务都可以。** 点击任务后，专注会记录到该任务。也可以不选任务直接开始，稍后在记录页面关联。
- **只记录完整结束的计时。** 中途重置的不会记录。
- **睡眠时间不计入。** 电脑进入睡眠或关机时，计时会停在当时的位置。
- **不打扰你。** 关闭窗口后，计时器仍在托盘中运行。还可以让小巧的悬浮计时器始终显示在其他窗口上方，右键点击即可开始或暂停。
- **专注时可以屏蔽通知。** 仅在专注进行时开启 Windows 的“请勿打扰”，暂停或结束后恢复原状。这是实验功能，默认关闭。
- **只用键盘也能操作。** 标准键可以完成所有操作，也可以开启 Vim 风格的按键。
- **浅色和深色主题**，每种模式都可以设置自己喜欢的颜色。
- **可以显示在 Discord 上。** 在设置中开启后，别人可以在 Discord 上看到你正在专注还是休息，以及剩余时间。默认关闭。
- **有新版本时会提示。** 只在设置旁边显示一个小圆点，而且不会在专注途中出现。可以关闭检查。
- **五种语言。** 简体中文、繁体中文、英语、日语和韩语。界面语言跟随 Windows 的首选语言，也可以在设置中选择。

## 支持的系统

需要 Windows 11（64 位）。无法安装在 Windows 10 上，也没有 Linux 和 macOS 版本。

## 安装

从[最新版本](https://github.com/egowa/fermatock/releases/latest)下载 `Fermatock-Setup-<版本号>.exe` 并运行。它只为你的账户安装，不需要管理员权限。你也可以[从源代码构建](#从源代码构建)。

应用没有代码签名，因此可能会出现以下警告：

- **下载时：** 浏览器可能会阻止该文件，或提示这个文件不常被下载。请在浏览器的下载列表中选择保留。
- **运行时：** 可能会出现“Windows 已保护你的电脑”。请选择**更多信息**，再选择**仍要运行**。

如果想在运行前核对文件，请在 PowerShell 中运行下面的命令，并将结果与发布页面上的 SHA-256 进行比较。不区分大小写。如果两者不同，请不要运行该文件。

```
Get-FileHash "$HOME\Downloads\Fermatock-Setup-*.exe"
```

## 快捷键

| 操作 | 标准键 | Vim |
|---|---|---|
| 开始 · 暂停 · 继续 | <kbd>Space</kbd> | <kbd>Space</kbd> |
| 重置 | <kbd>Ctrl</kbd>+<kbd>R</kbd> | <kbd>r</kbd> |
| 模式：专注 / 短休息 / 长休息 | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> |
| 切换区域：任务 · 未关联 · 全部记录 | <kbd>←</kbd> / <kbd>→</kbd> | <kbd>h</kbd> / <kbd>l</kbd> |
| 选择项目 | <kbd>↑</kbd> / <kbd>↓</kbd> | <kbd>k</kbd> / <kbd>j</kbd> |
| 执行 · 打开所选项 | <kbd>Enter</kbd> | <kbd>Enter</kbd> |
| 添加任务 | <kbd>Ctrl</kbd>+<kbd>N</kbd> | <kbd>o</kbd> |
| 开启 / 关闭悬浮计时器 | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | <kbd>f</kbd> |
| 输入命令（`:timer 5` 等） | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | <kbd>:</kbd> |
| 查看所有按键 | <kbd>F1</kbd> | <kbd>?</kbd> |

所有界面都可以不用鼠标操作。左右键切换区域，上下键选择项目。在记录界面按 <kbd>Enter</kbd>，可以选择要关联的任务。在设置中，上下键选择项目，左右键调整数值。回答确认提问时，用左右键或 <kbd>Tab</kbd> 选择按钮后按 <kbd>Enter</kbd>，也可以按 <kbd>Y</kbd>（放弃）或 <kbd>N</kbd>、<kbd>Esc</kbd>（继续专注）。

Vim 键默认关闭，可以在设置中开启。标准键始终可用。

还可以开启一个在任何程序中都能开始或暂停计时的快捷键。默认关闭，初始组合是 <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>，可以在设置中更改。

## 你的数据

任务、记录和设置只保存在这台电脑的 `%APPDATA%\Fermatock` 中。应用没有账户，也不收集使用数据，所有功能都可以离线使用。

只有检查新版本时才会联网。应用大约每天一次向 GitHub 查询最新的版本号。请求中只有应用的名称，不包含关于你、你的电脑或任务的任何信息，但和访问其他网站一样，GitHub 能看到你的 IP 地址。有新版本时，设置旁边会出现一个小圆点，下载和安装由你自己进行。在设置中关闭检查后，应用完全不会联网。

开启 Discord 状态显示后，应用会把专注或休息状态、完成的专注次数和结束时间交给这台电脑上的 Discord，由 Discord 显示给能看到你活动状态的人。不会发送任务名称和记录。

- `takt.db` 是包含所有内容的 SQLite 文件（文件名沿用了应用以前的名称）。`backups` 中有最近三天的副本。
- 要换到另一台电脑，请先退出应用，再复制这个文件夹。
- 卸载后这个文件夹会保留。如果不需要，请手动删除。

## 从源代码构建

需要 Rust（MSVC 工具链）和 Visual Studio Build Tools 的 C++ 组件。

```
cargo test
cargo build --release
```

生成的文件是 `target\release\fermatock.exe`。要制作安装程序，请安装 [Inno Setup 6](https://jrsoftware.org/isinfo.php)，然后运行 `ISCC.exe installer\setup.iss`。

应用用 Rust 编写，界面使用 [Slint](https://slint.dev/) 制作。构建、测试和翻译的方法见 [CONTRIBUTING.md](CONTRIBUTING.md)，代码结构见 [docs/architecture.md](docs/architecture.md)（英文）。

## 许可证

[MIT](LICENSE)。应用使用的库各有自己的许可证，列在 [`installer/licenses.txt`](installer/licenses.txt) 中。

界面按照 Slint 的[免版税许可证](https://slint.dev/legal/royalty-free/)使用 Slint，该许可证要求应用标明由 Slint 制作。如果你分发修改后的版本，请保留“关于 Fermatock”页面上的 Slint 标志。
