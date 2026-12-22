; 설치 프로그램(7단계, 7-1). Inno Setup 6.
;   ISCC.exe installer\setup.iss                    -> dist\<앱 이름>-Setup-<버전>.exe
;   시험용: tools\installtest.py 가 /D로 별도 앱 ID·이름·폴더·데이터 폴더를 준다(사용자의 실제 설치·데이터와 섞이지 않게).
;
; 원칙: 사용자 단위(관리자 권한 없음), 할 일·기록(%APPDATA% 아래 폴더)은 만들지도 지우지도 않는다.
; 떠 있는 앱 끝내기와 자동 실행 정리는 앱의 실행 파일이 직접 한다(--quit-wait, --take-autostart, --forget-autostart).
;
; 앱 이름이 바뀌어도 AppGuid는 바꾸지 않는다. 그래야 옛 이름으로 설치한 것을 새 버전으로 바꾸고 설치 목록에 하나만 남는다
; (docs/14-rename.md). 이름은 모두 실행 파일에서 읽으므로 이 파일에서 고칠 것은 아래 Exe 한 줄이다(tools/set_name.py가 고친다).

#ifndef AppGuid
  #define AppGuid "7C1D0B52-5E0B-4B7E-9F0C-2B6C5B7F3A61"
#endif
#ifndef Exe
  #define Exe "..\target\release\fermatock.exe"
#endif
; 앱 이름은 실행 파일에서 읽는다(.cargo/config.toml의 APP_NAME).
#define AppName GetStringFileInfo(Exe, "ProductName")
#ifndef AppTitle
  #define AppTitle AppName
#endif
#ifndef DirName
  #define DirName AppName
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif
#ifndef OutName
  #define OutName AppName + "-Setup"
#endif
; 시험용 실행 인자(예: --data "C:\...\data"). 실제 설치에서는 비어 있다.
#ifndef ExtraArgs
  #define ExtraArgs ""
#endif
#define Ver GetStringFileInfo(Exe, "ProductVersion")
; 데이터 폴더 이름(.cargo/config.toml의 APP_ID). 실행 파일의 InternalName에 들어 있다.
#define DataDir GetStringFileInfo(Exe, "InternalName")
#define ExeName GetStringFileInfo(Exe, "OriginalFilename")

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
; 폴더 이름도 앱 이름을 따른다. 옛 이름의 폴더는 새것을 다 설치한 뒤 지운다(아래 RemoveOldInstall).
UsePreviousAppDir=no
DisableReadyPage=yes
CloseApplications=no
WizardStyle=modern
SetupIconFile=..\crates\app\assets\icon.ico
UninstallDisplayIcon={app}\{#ExeName}
UninstallDisplayName={#AppTitle}
OutputDir={#OutDir}
OutputBaseFilename={#OutName}-{#Ver}
Compression=lzma2/max
SolidCompression=yes
; 묻지 않고 Windows 표시 언어를 따른다. 아래에 없는 언어면 맨 위의 영어. 홍콩·마카오는 번체, 싱가포르는 간체가 된다.
ShowLanguageDialog=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
; 중국어 문구 파일은 Inno Setup에 들어 있지 않아 직접 옮겼다.
Name: "zh_CN"; MessagesFile: "compiler:Default.isl,lang\zh-CN.isl"
Name: "zh_TW"; MessagesFile: "compiler:Default.isl,lang\zh-TW.isl"

[LangOptions]
ja.DialogFontName=Yu Gothic UI
ja.WelcomeFontName=Yu Gothic UI

[CustomMessages]
; 함께 설치한 사용 설명 중 이 언어의 것
en.Guide=guide.en.html
ko.Guide=guide.ko.html
ja.Guide=guide.ja.html
zh_CN.Guide=guide.zh-CN.html
zh_TW.Guide=guide.zh-TW.html
en.DesktopIcon=Create a desktop shortcut
ko.DesktopIcon=바탕 화면에 바로 가기 만들기
ja.DesktopIcon=デスクトップにショートカットを作成
zh_CN.DesktopIcon=创建桌面快捷方式
zh_TW.DesktopIcon=建立桌面捷徑
en.RunApp=Start {#AppName}
ko.RunApp={#AppName} 실행
ja.RunApp={#AppName}を起動
zh_CN.RunApp=启动 {#AppName}
zh_TW.RunApp=啟動 {#AppName}
en.ShowGuide=Open the user guide
ko.ShowGuide=사용 설명 보기
ja.ShowGuide=使い方ガイドを開く
zh_CN.ShowGuide=打开使用说明
zh_TW.ShowGuide=開啟使用說明
en.CannotQuitInstall={#AppName} is still running and couldn't be closed. Right-click the tray icon, choose Quit, and run the installer again.
ko.CannotQuitInstall=실행 중인 {#AppName} 앱을 끝내지 못했습니다. 트레이 아이콘을 오른쪽 클릭해 "종료"를 누른 뒤 다시 설치하세요.
ja.CannotQuitInstall=起動中の{#AppName}を終了できませんでした。トレイアイコンを右クリックして「終了」を選んでから、もう一度インストールしてください。
zh_CN.CannotQuitInstall={#AppName} 正在运行，无法将其关闭。请右键点击托盘图标，选择“退出”，然后重新安装。
zh_TW.CannotQuitInstall={#AppName} 正在執行，無法將其關閉。請在系統匣圖示上按右鍵，選擇「結束」，再重新安裝。
en.CannotQuitUninstall={#AppName} is still running and couldn't be closed. Right-click the tray icon, choose Quit, and uninstall again.
ko.CannotQuitUninstall=실행 중인 {#AppName} 앱을 끝내지 못했습니다. 트레이 아이콘을 오른쪽 클릭해 "종료"를 누른 뒤 다시 제거하세요.
ja.CannotQuitUninstall=起動中の{#AppName}を終了できませんでした。トレイアイコンを右クリックして「終了」を選んでから、もう一度アンインストールしてください。
zh_CN.CannotQuitUninstall={#AppName} 正在运行，无法将其关闭。请右键点击托盘图标，选择“退出”，然后重新卸载。
zh_TW.CannotQuitUninstall={#AppName} 正在執行，無法將其關閉。請在系統匣圖示上按右鍵，選擇「結束」，再重新解除安裝。
en.Uninstalled={#AppName} was uninstalled.%n%nYour tasks and history were kept. To delete them too, delete this folder:
ko.Uninstalled={#AppName} 앱을 제거했습니다.%n%n할 일과 기록은 남겨 두었습니다. 지우려면 아래 폴더를 직접 지우세요.
ja.Uninstalled={#AppName}をアンインストールしました。%n%nタスクと記録は残してあります。削除するには、次のフォルダーを削除してください。
zh_CN.Uninstalled={#AppName} 已卸载。%n%n任务和记录仍然保留。如需删除，请手动删除以下文件夹：
zh_TW.Uninstalled={#AppName} 已解除安裝。%n%n任務和紀錄仍然保留。如需刪除，請自行刪除下列資料夾：

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "{#ExeName}"; Flags: ignoreversion
Source: "guide.en.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "guide.ko.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "guide.ja.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "guide.zh-CN.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "guide.zh-TW.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "licenses.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

; 공개 전의 초기 빌드는 설명이 한국어 하나(guide.html)였다.
[InstallDelete]
Type: files; Name: "{app}\guide.html"

[Icons]
Name: "{userprograms}\{#AppTitle}"; Filename: "{app}\{#ExeName}"; Parameters: "{#ExtraArgs}"; WorkingDir: "{app}"
Name: "{userdesktop}\{#AppTitle}"; Filename: "{app}\{#ExeName}"; Parameters: "{#ExtraArgs}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#ExeName}"; Parameters: "{#ExtraArgs}"; Description: "{cm:RunApp}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{cm:Guide}"; Description: "{cm:ShowGuide}"; Flags: shellexec nowait postinstall skipifsilent unchecked

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1';

var
  { 이미 설치된 것(없으면 빈 글자). 이름이 바뀌기 전 버전이면 폴더, 실행 파일, 바로 가기 이름이 지금과 다르다. }
  OldDir, OldExe, OldUninstaller, OldTitle, OldTasks: String;

function RunApp(const Exe, Args: String): Boolean;
var Code: Integer;
begin
  Result := Exec(Exe, Args + ' ' + ExpandConstant('{#ExtraArgs}'), '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function OldValue(const Name: String): String;
begin
  if not RegQueryStringValue(HKCU, UninstallKey, Name, Result) then
    Result := '';
end;

{ Inno Setup 6.7.3은 체크 상자 자리를 배율 100%의 폭(13픽셀)으로 잡아 두고 상자는 화면 배율에 맞는 크기로 그린다.
  모자란 폭만큼 왼쪽으로 밀려나, 배율 200%에서는 상자의 왼쪽이 목록 밖으로 잘린다. 그만큼 목록의 왼쪽 여백을 넓힌다. }
procedure InitializeWizard();
var Margin: Integer;
begin
  Margin := ScaleX(4) + ScaleX(13) - 13;
  WizardForm.TasksList.Offset := Margin;
  WizardForm.RunList.Offset := Margin;
end;

{ 설치 직전: 새 실행 파일을 임시 폴더에 풀어 떠 있는 앱을 정상 종료시킨다(진행 중이면 일시정지로 저장). 옛 이름의 앱도 끝낸다. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('{#ExeName}');
  if not RunApp(ExpandConstant('{tmp}\{#ExeName}'), '--quit-wait') then
    Result := CustomMessage('CannotQuitInstall');
  { 새로 등록하면 사라지는 값이라 지금 읽어 둔다. }
  OldDir := RemoveBackslashUnlessRoot(OldValue('Inno Setup: App Path'));
  OldExe := RemoveQuotes(OldValue('DisplayIcon'));
  OldUninstaller := RemoveQuotes(OldValue('UninstallString'));
  OldTitle := OldValue('DisplayName');
  OldTasks := OldValue('Inno Setup: Selected Tasks');
end;

{ 옛 이름으로 설치한 것을 지운다. 우리가 설치했던 파일만 이름으로 지우고, 폴더는 비었을 때만 없앤다. }
procedure RemoveOldInstall();
var NewDir: String;
begin
  NewDir := ExpandConstant('{app}');
  if OldDir = '' then
    exit;
  if (CompareText(ExtractFileDir(OldExe), OldDir) = 0) and (CompareText(OldExe, NewDir + '\{#ExeName}') <> 0) then
    DeleteFile(OldExe);
  if CompareText(OldDir, NewDir) <> 0 then begin
    DeleteFile(OldDir + '\guide.html');
    DeleteFile(OldDir + '\guide.en.html');
    DeleteFile(OldDir + '\guide.ko.html');
    DeleteFile(OldDir + '\guide.ja.html');
    DeleteFile(OldDir + '\guide.zh-CN.html');
    DeleteFile(OldDir + '\guide.zh-TW.html');
    DeleteFile(OldDir + '\licenses.txt');
    DeleteFile(OldDir + '\LICENSE.txt');
    if CompareText(ExtractFileDir(OldUninstaller), OldDir) = 0 then begin
      DeleteFile(OldUninstaller);
      DeleteFile(ChangeFileExt(OldUninstaller, '.dat'));
      DeleteFile(ChangeFileExt(OldUninstaller, '.msg'));
    end;
    RemoveDir(OldDir);
  end;
  if (OldTitle <> '') and (CompareText(OldTitle, '{#AppTitle}') <> 0) then begin
    DeleteFile(ExpandConstant('{userprograms}\') + OldTitle + '.lnk');
    if Pos('desktopicon', OldTasks) > 0 then
      DeleteFile(ExpandConstant('{userdesktop}\') + OldTitle + '.lnk');
  end;
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then begin
    RunApp(ExpandConstant('{app}\{#ExeName}'), '--take-autostart');
    RemoveOldInstall();
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := True;
  if FileExists(ExpandConstant('{app}\{#ExeName}')) and not RunApp(ExpandConstant('{app}\{#ExeName}'), '--quit-wait') then begin
    Result := False;
    SuppressibleMsgBox(CustomMessage('CannotQuitUninstall'), mbError, MB_OK, IDOK);
  end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usUninstall) and FileExists(ExpandConstant('{app}\{#ExeName}')) then
    RunApp(ExpandConstant('{app}\{#ExeName}'), '--forget-autostart');
  if (Step = usPostUninstall) and not UninstallSilent then
    MsgBox(CustomMessage('Uninstalled') + #13#10 + ExpandConstant('{userappdata}\{#DataDir}'), mbInformation, MB_OK);
end;
