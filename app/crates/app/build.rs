fn main() {
    slint_build::compile("ui/main.slint").expect("slint compile");
    // 실행 파일 아이콘
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        // 작업 관리자·시작 앱 목록에 보이는 이름(기본값은 크레이트 설명문이라 길다)
        res.set("ProductName", "Takt").set("FileDescription", "Takt").set("OriginalFilename", "takt.exe");
        res.compile().expect("아이콘 리소스");
    }
}
