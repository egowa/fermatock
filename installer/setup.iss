; Installer script for Inno Setup 6.
;   ISCC.exe installer\setup.iss                    -> dist\<app name>-Setup-<version>.exe
;   For tests, tools\test_install.py passes a separate app ID, name, folder and data folder with /D, so that a test never
;   mixes with a real installation or real data.
;
; Principles: installed per user (no administrator rights); tasks and history (the folder under %APPDATA%) are never
; created or deleted here.
; Closing a running app and tidying the autostart entry are done by the app's own executable
; (--quit-wait, --take-autostart, --forget-autostart).
;
; AppGuid stays the same when the app is renamed. That way a copy installed under the old name is replaced by the new
; version and only one entry remains in the list of installed apps (docs/rename.md).
; Every name is read from the executable, so the only line to change in this file is Exe below (tools/set_name.py does it).

#ifndef AppGuid
  #define AppGuid "7C1D0B52-5E0B-4B7E-9F0C-2B6C5B7F3A61"
#endif
#ifndef Exe
  #define Exe "..\target\release\fermatock.exe"
#endif
; The app name is read from the executable (APP_NAME in .cargo/config.toml).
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
; Extra arguments for tests (for example --data "C:\...\data"). Empty in a real installation.
#ifndef ExtraArgs
  #define ExtraArgs ""
#endif
#define Ver GetStringFileInfo(Exe, "ProductVersion")
; Name of the data folder (APP_ID in .cargo/config.toml). It is the InternalName of the executable.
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
; The folder is named after the app too. A folder with the old name is removed after the new one is fully installed
; (RemoveOldInstall below).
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
; Follows the Windows display language without asking. A language not listed below gets English, the first entry.
; Hong Kong and Macau get Traditional Chinese; Singapore gets Simplified Chinese.
ShowLanguageDialog=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
; Inno Setup does not ship Chinese message files, so they were translated for this app.
Name: "zh_CN"; MessagesFile: "compiler:Default.isl,lang\zh-CN.isl"
Name: "zh_TW"; MessagesFile: "compiler:Default.isl,lang\zh-TW.isl"

[LangOptions]
ja.DialogFontName=Yu Gothic UI
ja.WelcomeFontName=Yu Gothic UI

[CustomMessages]
; The user guide in this language, among those installed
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
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

; Early builds before the first release had a single user guide, in Korean (guide.html).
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
  { What is already installed (empty if nothing). A version from before the rename has a different folder, executable
    and shortcut name. }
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

{ Inno Setup 6.7.3 reserves the width of a check box at 100% scaling (13 pixels) but draws the box at the size for the
  display's scaling. The box is pushed left by the missing width, so at 200% its left side is cut off by the edge of the
  list. Widen the left margin of the list by that much. }
procedure InitializeWizard();
var Margin: Integer;
begin
  Margin := ScaleX(4) + ScaleX(13) - 13;
  WizardForm.TasksList.Offset := Margin;
  WizardForm.RunList.Offset := Margin;
end;

{ Just before installing: extract the new executable to a temporary folder and use it to close a running app normally
  (a running session is saved as paused). An app with the old name is closed too. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('{#ExeName}');
  if not RunApp(ExpandConstant('{tmp}\{#ExeName}'), '--quit-wait') then
    Result := CustomMessage('CannotQuitInstall');
  { Registering again erases this value, so read it now. }
  OldDir := RemoveBackslashUnlessRoot(OldValue('Inno Setup: App Path'));
  OldExe := RemoveQuotes(OldValue('DisplayIcon'));
  OldUninstaller := RemoveQuotes(OldValue('UninstallString'));
  OldTitle := OldValue('DisplayName');
  OldTasks := OldValue('Inno Setup: Selected Tasks');
end;

{ Removes a copy installed under the old name. Only the files this installer put there are deleted, by name, and the
  folder is removed only if it is empty. }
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
