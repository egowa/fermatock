fn main() {
    slint_build::compile("ui/main.slint").expect("slint compile");
    // 실행 파일 아이콘
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        // 작업 관리자·시작 앱 목록에 보이는 이름(기본값은 크레이트 설명문이라 길다)
        let name = std::env::var("APP_NAME").expect(".cargo/config.toml의 APP_NAME");
        res.set("ProductName", &name).set("FileDescription", &name).set("OriginalFilename", &format!("{}.exe", name.to_lowercase()));
        // 설치 프로그램이 데이터 폴더 이름을 여기서 읽는다(installer/setup.iss)
        res.set("LegalCopyright", "Copyright (c) 2026 egowa. MIT License.");
        res.set("InternalName", &std::env::var("APP_ID").expect(".cargo/config.toml의 APP_ID"));
        res.compile().expect("아이콘 리소스");
    }
}
