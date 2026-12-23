//! Languages that use a translation table (Japanese, Simplified and Traditional Chinese): the characters belong to that language,
//! terms are the same on every screen, and every file that goes into the installer is there. Missing strings are checked by
//! translations.rs. The language is one per process, so only one test in this file changes the language.

use std::path::Path;
use takt_app::command::{self, Command, COMMANDS};
use takt_app::{keymap, text};
use takt_core::{lang, Lang, Mode, Status};

const NEW: [Lang; 3] = [Lang::Ja, Lang::ZhCn, Lang::ZhTw];

fn hangul(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '가'..='힣' | 'ㄱ'..='ㅣ'))
}

fn kana(s: &str) -> bool {
    s.chars().any(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ'))
}

/// Characters used only in Simplified or only in Traditional (paired by position). Only those likely to appear in this app's strings.
const SIMPLIFIED: &str = "时间开关设专览录计数据备软务删页应闭启动这来为会从对无记标题选择输键钮缩显隐说语颜连网络发长还进复剩运后处现实终错误边电脑创窗转换调认钟";
const TRADITIONAL: &str = "時間開關設專覽錄計數據備軟務刪頁應閉啟動這來為會從對無記標題選擇輸鍵鈕縮顯隱說語顏連網絡發長還進復剩運後處現實終錯誤邊電腦創窗轉換調認鐘";

/// The character, if `text` contains one from the other script.
fn stray(l: Lang, text: &str) -> Option<char> {
    let only = |a: &str, b: &str| a.chars().zip(b.chars()).filter(|(x, y)| x != y).map(|(x, _)| x).collect::<String>();
    let wrong = match l {
        Lang::ZhCn => only(TRADITIONAL, SIMPLIFIED),
        Lang::ZhTw => only(SIMPLIFIED, TRADITIONAL),
        _ => return None,
    };
    text.chars().find(|c| wrong.contains(*c))
}

#[track_caller]
fn check_script(l: Lang, what: &str, s: &str) {
    assert!(!hangul(s), "{} {}: Korean left over: {}", l.id(), what, s);
    if l != Lang::Ja {
        assert!(!kana(s), "{} {}: Japanese mixed in: {}", l.id(), what, s);
    }
    assert_eq!(stray(l, s), None, "{} {}: Simplified and Traditional mixed: {}", l.id(), what, s);
}

#[test]
fn tables_use_the_right_characters() {
    assert_eq!(SIMPLIFIED.chars().count(), TRADITIONAL.chars().count());
    for l in NEW {
        for (ko, _, out) in l.rows() {
            check_script(l, ko, out);
            // Quotation marks differ between Taiwan and mainland China
            if l == Lang::ZhTw {
                assert!(!out.contains(['“', '”']), "Traditional Chinese uses 「」 as quotation marks: {}", out);
            }
        }
    }
}

/// The glossary (docs/translating.md). When a Korean string contains the word on the left, its translation must contain that
/// language's word.
#[test]
fn terms_are_the_same_everywhere() {
    const TERMS: &[(&str, [&str; 3])] = &[
        ("짧은 휴식", ["短い休憩", "短休息", "短休息"]),
        ("긴 휴식", ["長い休憩", "长休息", "長休息"]),
        ("집중", ["集中", "专注", "專注"]),
        ("할 일", ["タスク", "任务", "任務"]),
        ("플로팅 타이머", ["フローティングタイマー", "悬浮计时器", "浮動計時器"]),
        ("설정 화면", ["設定", "设置", "設定"]),
        ("백업", ["バックアップ", "备份", "備份"]),
        ("완료한 할 일", ["完了したタスク", "已完成的任务", "已完成的任務"]),
        ("새 버전", ["新しいバージョン", "新版本", "新版本"]),
    ];
    // Places where the term is shortened or worded differently
    const EXCEPT: &[&str] = &["새 버전", "할 일을 시작하기 쉽게 돕는 집중 타이머", "닫기 · 할 일 화면 · 풀기", "최소화하거나 닫으면 플로팅 타이머 띄우기", "저장 파일이 더 새 버전의 {}에서 만들어졌습니다(파일 v{}, 이 프로그램 v{}). 파일은 그대로 두었습니다."];
    let mut wrong = Vec::new();
    for (i, l) in NEW.into_iter().enumerate() {
        for (ko, _, out) in l.rows().iter().filter(|r| !EXCEPT.contains(&r.0)) {
            for (term, words) in TERMS.iter().filter(|(t, _)| ko.contains(t)) {
                if !out.contains(words[i]) {
                    wrong.push(format!("{}: '{}' must be written '{}': {} / {}", l.id(), term, words[i], ko, out));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Places where several strings are joined, and units.
#[test]
fn joined_text_reads_naturally() {
    const MIN: i64 = 60_000;
    let want = [
        ["集中終了 · 次は短い休憩", "1時間15分", "3回", "今日 12:00", "12/3 12:00"],
        ["专注结束 · 准备短休息", "1 小时 15 分钟", "3 次", "今天 12:00", "12/3 12:00"],
        ["專注結束 · 準備短休息", "1 小時 15 分鐘", "3 次", "今天 12:00", "12/3 12:00"],
    ];
    let today = takt_platform::LocalTime { year: 2026, month: 12, day: 23, hour: 12, minute: 0 };
    let earlier = takt_platform::LocalTime { day: 3, ..today };
    for (l, w) in NEW.into_iter().zip(want) {
        lang::set(l);
        let got = [
            text::status_line(Mode::ShortBreak, Status::Ready, Some(Mode::Focus)),
            text::duration(75 * MIN),
            text::task_progress(3, None),
            text::record_when(today, today),
            text::record_when(earlier, today),
        ];
        assert_eq!(got.each_ref().map(String::as_str), w, "{}", l.id());
        for m in Mode::ALL {
            for s in [Status::Ready, Status::Running, Status::Paused] {
                check_script(l, "tray", &format!("{} {} {}", text::tray_tip(m, s, 90_000, Some(m)), text::tray_status(m, s, 90_000), text::window_title(m, s, 90_000)));
            }
        }
        for r in keymap::help_rows(None) {
            check_script(l, "key help", &format!("{} {} {}", r.group, r.label, r.standard));
        }
        // The unit can be typed just as the command list shows it, and full-width characters entered by an IME are read too.
        let unit = COMMANDS[0].arg.unwrap().get();
        for line in [format!(":timer 5 {}", unit), format!(":timer 5{}", unit), "：ｔｉｍｅｒ　５".into(), ":timer 5分".into()] {
            assert_eq!(command::parse(&line), Ok(Some(Command::Timer(5))), "{}: {}", l.id(), line);
        }
        assert_eq!(command::parse("：ａｄｄ　Ａ社へ返信"), Ok(Some(Command::Add("Ａ社へ返信".into()))), "the title stays as typed");
    }
}

/// User guide and installer screens: every language has them, the guides have the same structure, and they name nothing that
/// is not in the interface.
#[test]
fn installer_and_guides_cover_every_language() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{}: {}", name, e));
    let iss = read("setup.iss");
    let english = read("guide.en.html");
    let messages: Vec<&str> = iss.lines().filter_map(|l| l.strip_prefix("en.")?.split_once('=')).map(|(k, _)| k).collect();
    assert!(messages.len() >= 7, "{:?}", messages);
    for l in Lang::ALL {
        let file = format!("guide.{}.html", l.id());
        assert!(iss.contains(&format!("Source: \"{}\"", file)), "setup.iss [Files] has no {}", file);
        let name = l.id().replace('-', "_"); // the language name inside setup.iss
        assert!(iss.contains(&format!("Name: \"{}\"; MessagesFile:", name)), "setup.iss [Languages] has no {}", name);
        for m in &messages {
            assert!(iss.contains(&format!("\n{}.{}=", name, m)), "setup.iss [CustomMessages] has no {}.{}", name, m);
        }
        let guide = read(&file);
        for tag in ["<h2>", "<li>", "<tr>", "<kbd>", "<code>", "<b>"] {
            assert_eq!(guide.matches(tag).count(), english.matches(tag).count(), "{}: the number of {} differs from English", file, tag);
        }
        if NEW.contains(l) {
            check_script(*l, &file, &guide);
            // The setting names the guide mentions must match the interface strings.
            for (ko, en) in [("하루에 한 번 새 버전 확인", "Check for a new version once a day"), ("Discord에 타이머 상태 보이기", "Show timer status on Discord"), ("종료", "Quit"), ("기록", "History"), ("집중하는 동안 방해 금지 켜기 (실험 기능)", "Do not disturb while focusing (experimental)"), ("어느 프로그램에서나 되는 시작·일시정지 키", "Start or pause from any program")] {
                assert!(guide.contains(lang::find(*l, ko, en)), "{}: the interface string '{}' is missing", file, lang::find(*l, ko, en));
            }
            assert!(guide.contains(l.font()), "{}: the font differs from the app's", file);
        }
    }
    for name in ["zh-CN", "zh-TW"] {
        let isl = read(&format!("lang/{}.isl", name));
        let l = Lang::from_id(name).unwrap();
        check_script(l, "installer", isl.split("[Messages]").nth(1).unwrap());
        check_script(l, "installer", &iss.lines().filter(|x| x.starts_with(&format!("{}.", name.replace('-', "_")))).collect::<String>());
    }
}
