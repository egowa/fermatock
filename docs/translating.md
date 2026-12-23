# Languages and translating

This is the guide for adding a language or correcting a translation. It covers how the interface language is chosen, where the strings live, where the app name is set, the installer's languages, the steps for adding a language, the README screenshots, the glossary that translations must follow, and fonts.

The interface has five languages: Korean, English, Japanese, Simplified Chinese and Traditional Chinese. Korean and English are written side by side in the code. Every other language is one translation table under `crates/core/src/lang/`.

## How the language is chosen

- Settings → Window and keys → Language steps through System (the default), 한국어, English, 日本語, 简体中文 and 繁體中文 with the ‹ › buttons. The choice is stored under the key `ui.lang`.
- "System" means the first of these five languages in the Windows preferred languages list (the `Languages` value under `HKCU\Control Panel\International\User Profile`). This can differ from the Windows display language. If the list contains only languages the app does not have, the interface is English.
- Chinese is split by region and script: `zh-CN`, `zh-SG`, `zh-Hans` and plain `zh` are Simplified; `zh-TW`, `zh-HK`, `zh-MO` and `zh-Hant` are Traditional. When the tag names a script, as in `zh-Hans-HK`, the script wins.
- If the list cannot be read, the Windows display language is used instead. This fallback only tells Korean from everything else: Korean if the display language is Korean, otherwise English.
- A change takes effect at once in the main window, the floating timer, the tray menu and a notice that is already showing. No restart is needed. Task titles stay as the user wrote them. `crates/app/tests/language.rs` and, with the real executable, `tools/test_language.py` check this.
- For screenshots and tests: `--lang ko|en|ja|zh-CN|zh-TW` or the environment variable `TAKT_LANG`. Neither is saved, and both take precedence over the language chosen in Settings. The test tools compare interface text in Korean, so `tools/winproc.py` sets `TAKT_LANG=ko`.

## Where the strings live

| Strings | Place |
|---|---|
| Fixed interface text, and the names read by screen readers | `crates/app/ui/strings.slint` |
| Text with values in it, notices, errors | `crates/app/src/text.rs` |
| Keyboard shortcuts list, commands, color names, sound names | in each table (`keymap.rs`, `command.rs`, `colors.rs`, `sound.rs`) as `msg("한국어", "English")` |
| Storage and timer errors | the error messages of each crate (`tr!`) |
| Text sent to Discord | `crates/app/src/presence.rs` |

- Korean and English are written on the same line, so that neither can be forgotten: `t("집중", "Focus")` in Slint, and `tr!`, `pick` and `msg` in Rust. The Korean string and the English string together are the lookup key of the translation tables. Changing one character of either means every table needs the same change.
- Japanese and Chinese are in the translation table files `ja.rs`, `zh_cn.rs` and `zh_tw.rs` under `crates/core/src/lang/`. One row is `(Korean, English, translation)`. A string that is not found in a table is shown in English.
- To correct a translation, edit only the third field of its row. The first two fields have to match the code exactly.
- `crates/app/tests/translations.rs` fails when a table lacks a string, still has one that is no longer used, has a duplicate or an empty translation, or uses different placeholders than the English.
- `crates/app/tests/languages.rs` finds Korean left in a translation, Simplified and Traditional characters mixed, a glossary term (below) translated differently, and a language missing from the installer or from the user guides (the HTML files `installer/guide.<id>.html`, installed next to the executable and opened from the About screen).
- `crates/app/tests/english.rs` checks that no Korean is left anywhere in the English interface, that every fixed string has both languages, and that no other `.slint` file contains strings of its own.
- A placeholder is written `{}` or `{0}` only. A format such as `{:02}` cannot be used in a translation table; format the value first and pass the result.
- A notice is kept as its meaning (`Notice` in `text.rs`), not as text, and is turned into text when it is drawn. That is how a notice that is already showing follows a language change.
- English uses short statements and imperatives, in sentence case. The order of month and day differs between countries, so a record's date is written `Dec 20 09:30`, and `2025-12-20 09:30` for an earlier year.
- To compare the languages for clipped text, take screenshots of every screen, including the narrowest window: `py -3 tools\shots_lang.py <fermatock.exe> <folder>`. Also try other display scaling with `--scale 1` or `--scale 3`.

## The app name

The app name may change, so it is set in one place. `APP_NAME` in `.cargo/config.toml` is read by the interface, the window title, the tray and the executable's version information, and the installer reads it from the executable. To change the user guides, the READMEs and the executable name at the same time, run `py -3 tools\set_name.py <NewName>`. The GitHub repository is `APP_REPO` in the same file and is changed together with `--repo <owner/name>` (see [update-notice.md](update-notice.md)).

The name of the data folder under `%APPDATA%` and of the start-with-Windows registry entry is kept separately as `APP_ID` and is changed with `--id`. Earlier names stay in `APP_OLD_IDS`; the first run under a new name carries over the data and the autostart entry (see [rename.md](rename.md)).

The name shown in a Discord activity is not sent by the app. Discord shows the name registered in the Discord developer portal (see [discord-presence.md](discord-presence.md)). After a rename, change it there too. The application ID stays the same.

## The installer

The installer contains all five languages and does not ask. It follows the Windows display language and falls back to English. For Chinese, Hong Kong and Macau get Traditional and Singapore gets Simplified; Inno Setup does not substitute Simplified for Traditional or the other way round.

The installer and the app's "System" setting use different rules: Inno Setup looks only at the display language. On a PC whose display language is English and whose first preferred language is Korean, only the installer is in English.

The Japanese messages are the ones that ship with Inno Setup. Chinese does not ship with it, so the messages were translated in `installer/lang/zh-CN.isl` and `zh-TW.isl`. These files contain only the messages of the pages this installer shows. If a new page is turned on in `installer/setup.iss` (choosing a folder, a license agreement and so on), add its messages; a message that is missing appears in English.

## Adding a language

Only the translation table and a few lists change. The `.slint` files and the code that contains the strings are not touched, and the language appears in the Language row of Settings by itself.

1. In `crates/core/src/lang.rs`, add the language at the **end** of the `Lang` enum and of `Lang::ALL` (Korean stays at position 0 and English at 1, because `strings.slint` uses these positions), declare the table module next to `mod ja;`, and add an entry to `info` with:
   - `id`: the name stored in the settings, also used in the user guide's file name (`ja`, `zh-CN`);
   - `name`: the name shown in Settings, written in that language;
   - `tags`: the beginnings of the system language names that select it, in lower case. The longest match wins. Traditional Chinese, for example, has `["zh-hant", "zh-tw", "zh-hk", "zh-mo"]`;
   - `font`: the Windows font for this language;
   - `rows`: the translation table.
2. Create the table file `crates/core/src/lang/<module>.rs` (for example `zh_cn.rs`) with `pub(super) const ROWS: &[Row]`, like `ja.rs`. One row is `(Korean, English, translation)`. Start with an empty table (`&[]`).
3. Run `cargo test -p takt-app --test translations`. It prints every missing string as a row ready to paste into the table. Fill in the third field. Leave `{}` as it is; when the word order changes, write `{0}` and `{1}`. The same test reports strings that change or are added later.
4. If dates are not written month/day, add the language to `record_when` in `crates/app/src/text.rs`.
5. Write the user guide `installer/guide.<id>.html` and add it to `[Files]` in `installer/setup.iss` and to the files that `RemoveOldInstall` deletes there. For the installer's own pages, add the language to `[Languages]` and to every message under `[CustomMessages]`; in `setup.iss` the language is named with `_` in place of `-` (`zh_CN`). If Inno Setup does not ship messages for the language, add an `.isl` file under `installer/lang/` as for Chinese. `languages.rs` checks the `[Files]`, `[Languages]` and `[CustomMessages]` entries, and that the guide has the same structure as the English guide (the same number of `<h2>`, `<li>`, `<tr>`, `<kbd>`, `<code>` and `<b>` elements), names settings with the interface's own wording, and uses the font from step 1. An installation without the guide file opens the English guide.
6. Run `py -3 tools\shots_lang.py <fermatock.exe> <folder> <id>` and check that no text is cut off, down to the narrowest window. In Settings, if a single row is wider than the window, the whole right side of that screen is pushed out and clipped; shorten the translation of that row.
7. In `crates/app/tests/languages.rs`, add the language to `NEW`, add its column to the glossary terms in `TERMS` and its expected strings to `joined_text_reads_naturally`, and extend `check_script` if the language has characters that must not appear in another language. Add the `id` to `LANGS` in `tools/winproc.py`. Add a column to the glossary below.
8. When all of that is done, take the README screenshots (next section), write `README.<id>.md`, and update the language links at the top of every `README*.md`, the "Five languages" line in each README, and the language note in each user guide.

## README screenshots

Each language uses three pictures: `docs/images/<id>-tasks.png`, `<id>-records.png` and `<id>-settings.png`. Take all five languages in one run from the repository root. To retake a single view, pass for example `--only settings`; to take one language, add its `id` after the folder.

```
py -3 tools\hidden.py tools\shots_lang.py <fermatock.exe> docs\images --only tasks,records,settings --width 600 --at 15:20
```

- `tools/hidden.py` runs the tool on a desktop that is not visible, so the screen in use is not covered. The tasks and records are the sample data of `--demo`, created in a temporary data folder.
- The Settings picture shows the defaults of a fresh installation. Retake it when a default or a setting changes.
- The current pictures were taken at 200% display scaling and reduced to a width of 600. `--at` sets the time of the newest record to 15:20. The date is the day the picture is taken, so take all five languages on the same day.
- After the reduction to 256 colors, the delete × must still be red and the dot in the title bar icon orange. If they are gray, the color reduction method is wrong.

## Glossary

Translations use these terms. `languages.rs` enforces the main ones in every string (`TERMS`).

| Korean | English | Japanese | Simplified Chinese | Traditional Chinese |
|---|---|---|---|---|
| 집중 | Focus | 集中 | 专注 | 專注 |
| 짧은 휴식 | Short break | 短い休憩 | 短休息 | 短休息 |
| 긴 휴식 | Long break | 長い休憩 | 长休息 | 長休息 |
| 세션 | session | セッション ("this session" is 今回) | 计时 ("this session" is 本次) | 計時 ("this session" is 這次) |
| 순환 | Cycle | サイクル | 循环 | 循環 |
| 시작 / 일시정지 / 재개 | Start / Pause / Resume | 開始 / 一時停止 / 再開 | 开始 / 暂停 / 继续 | 開始 / 暫停 / 繼續 |
| 초기화 | Reset | リセット | 重置 | 重設 |
| 준비 | Ready | 開始前 | 待开始 | 待開始 |
| 할 일 | Task | タスク | 任务 | 任務 |
| 기록 | History | 記録 | 记录 | 紀錄 |
| 할당 / 미할당 | Assign / Unassigned | 割り当て / 未割り当て | 关联 / 未关联 | 指定 / 未指定 |
| 설정 | Settings | 設定 | 设置 | 設定 |
| 기본(값) | Default | 既定 | 默认 | 預設 |
| 저장 | Save | 保存 | 保存 | 儲存 |
| 추가 | Add | 追加 | 添加 | 新增 |
| 실행 취소 | Undo | 元に戻す | 撤销 | 復原 |
| 건너뛰기 | Skip | スキップ | 跳过 | 略過 |
| 종료 | Quit | 終了 | 退出 | 結束 |
| 플로팅 타이머 | Floating timer | フローティングタイマー | 悬浮计时器 | 浮動計時器 |
| 트레이 | tray | トレイ | 托盘 | 系統匣 |
| 명령어 | Commands | コマンド | 命令 | 指令 |
| 강조색 | Accent | アクセント | 强调色 | 強調色 |
| 백업 / 되살리기 | backup / restore | バックアップ / 復元 | 备份 / 恢复 | 備份 / 還原 |
| 앱 | app | アプリ | 应用 | 應用程式 |

- Japanese: notices are written in the です・ます form; buttons and names end in a noun. Parentheses are （） and quotation marks are 「」. No space is put around digits and Latin letters.
- Chinese: one space is put around digits and Latin letters. Quotation marks are “” in Simplified and 「」 in Traditional. Traditional Chinese is written in the words used in Taiwan, not converted from Simplified character by character (软件, 文件, 默认, 设置 become 軟體, 檔案, 預設, 設定).
- The app name, Vim, Discord, GitHub and Windows are not translated.

## Fonts

No font is bundled. The app uses the fonts that come with Windows 11: Malgun Gothic, Segoe UI, Yu Gothic UI, Microsoft YaHei UI and Microsoft JhengHei UI, one per interface language. Han characters whose shape differs between countries, such as 直, 骨 and 角, are drawn in the shape of the interface language. A Chinese task title in the Japanese interface is therefore shown with Japanese glyphs. Only characters that the interface font lacks (Hangul or Simplified-only characters in the Japanese interface, for example) are drawn with another font.

Slint 1.19 picks a single fallback font for Han characters. Left alone, characters that exist only in Simplified Chinese (图, 头, 误 and others) would appear as blanks in the Korean, English and Japanese interfaces. `crates/app/src/fonts.rs` chains the Japanese, Simplified and Traditional fonts as fallbacks (the `HAN` list; a new language written with Han characters belongs there too). This relies on Slint's `unstable-fontique-012` feature: when upgrading Slint, check whether the name has changed, and verify with the `mixed` screenshot of `shots_lang.py`.
