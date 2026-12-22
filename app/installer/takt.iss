; Takt 설치 프로그램(7단계, 7-1). Inno Setup 6.
;   ISCC.exe installer\takt.iss                     -> dist\Takt-Setup-<버전>.exe
;   시험용: tools\installtest.py 가 /D로 별도 앱 ID·이름·폴더·데이터 폴더를 준다(사용자의 실제 설치·데이터와 섞이지 않게).
;
; 원칙: 사용자 단위(관리자 권한 없음), 할 일·기록(%APPDATA%\Takt)은 만들지도 지우지도 않는다.
; 떠 있는 Takt 끝내기와 자동 실행 정리는 takt.exe가 직접 한다(--quit-wait, --forget-autostart).

#ifndef AppGuid
  #define AppGuid "7C1D0B52-5E0B-4B7E-9F0C-2B6C5B7F3A61"
#endif
#ifndef AppTitle
  #define AppTitle "Takt"
#endif
#ifndef DirName
  #define DirName "Takt"
#endif
#ifndef Exe
  #define Exe "..\target\release\takt.exe"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif
#ifndef OutName
  #define OutName "Takt-Setup"
#endif
; 시험용 실행 인자(예: --data "C:\...\data"). 실제 설치에서는 비어 있다.
#ifndef ExtraArgs
  #define ExtraArgs ""
#endif
#define Ver GetStringFileInfo(Exe, "ProductVersion")

[Setup]
AppId={{{#AppGuid}}
AppName={#AppTitle}
AppVersion={#Ver}
AppVerName={#AppTitle} {#Ver}
VersionInfoVersion={#Ver}
DefaultDirName={localappdata}\Programs\{#DirName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
CloseApplications=no
WizardStyle=modern
SetupIconFile=..\crates\app\assets\icon.ico
UninstallDisplayIcon={app}\takt.exe
UninstallDisplayName={#AppTitle}
OutputDir={#OutDir}
OutputBaseFilename={#OutName}-{#Ver}
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

[Tasks]
Name: "desktopicon"; Description: "바탕 화면에 바로 가기 만들기"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "takt.exe"; Flags: ignoreversion
Source: "guide.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "licenses.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppTitle}"; Filename: "{app}\takt.exe"; Parameters: "{#ExtraArgs}"; WorkingDir: "{app}"
Name: "{userdesktop}\{#AppTitle}"; Filename: "{app}\takt.exe"; Parameters: "{#ExtraArgs}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\takt.exe"; Parameters: "{#ExtraArgs}"; Description: "Takt 실행"; Flags: nowait postinstall skipifsilent
Filename: "{app}\guide.html"; Description: "사용 설명 보기"; Flags: shellexec nowait postinstall skipifsilent unchecked

[Code]
function RunTakt(const Exe, Args: String): Boolean;
var Code: Integer;
begin
  Result := Exec(Exe, Args + ' ' + ExpandConstant('{#ExtraArgs}'), '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ 설치 직전: 새 실행 파일을 임시 폴더에 풀어 떠 있는 Takt를 정상 종료시킨다(진행 중이면 일시정지로 저장). }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('takt.exe');
  if not RunTakt(ExpandConstant('{tmp}\takt.exe'), '--quit-wait') then
    Result := '실행 중인 Takt를 끝내지 못했습니다. 트레이 아이콘을 오른쪽 클릭해 "종료"를 누른 뒤 다시 설치하세요.';
end;

function InitializeUninstall(): Boolean;
begin
  Result := True;
  if FileExists(ExpandConstant('{app}\takt.exe')) and not RunTakt(ExpandConstant('{app}\takt.exe'), '--quit-wait') then begin
    Result := False;
    SuppressibleMsgBox('실행 중인 Takt를 끝내지 못했습니다. 트레이 아이콘을 오른쪽 클릭해 "종료"를 누른 뒤 다시 제거하세요.', mbError, MB_OK, IDOK);
  end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usUninstall) and FileExists(ExpandConstant('{app}\takt.exe')) then
    RunTakt(ExpandConstant('{app}\takt.exe'), '--forget-autostart');
  if (Step = usPostUninstall) and not UninstallSilent then
    MsgBox('Takt를 제거했습니다.'#13#10#13#10'할 일과 기록은 남겨 두었습니다. 지우려면 아래 폴더를 직접 지우세요.'#13#10 + ExpandConstant('{userappdata}\Takt'), mbInformation, MB_OK);
end;
