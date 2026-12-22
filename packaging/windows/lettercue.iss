; LetterCue 的 Windows 安装包（Inno Setup 6.1 及以上）。
;
; 按当前用户安装，不需要管理员权限，装在 %LOCALAPPDATA%\Programs\LetterCue。
; 开始菜单快捷方式登记 AppUserModelID（LetterCue.LetterCue），通知因此显示为 LetterCue。
; 升级改名前（Parley，以及更早的 Letterdesk）的安装时沿用原来的安装目录，删除旧程序文件，并把桌面快捷方式和
; 开机启动项改为指向新程序（见 MigrateLegacyInstall）；配置、缓存和凭据由程序首次启动时迁移。
; 界面由程序自己绘制（Dioxus Native），不依赖 WebView2；卸载时询问是否同时删除本地数据。
;
; 自动更新（crates/desktop/src/update.rs）以 /LDUPDATE 运行安装包后立即退出程序：安装包先等它退出，
; 不重新选择任务（以免重新打开用户关掉的开机启动），装完或安装失败后运行 /LDRELAUNCH=<程序路径>
; 重新打开 LetterCue（带 /LDHIDDEN 时只在托盘中运行）。
;
; 构建（仓库根目录）：
;   cargo build --release -p lettercue-desktop -p lettercue-cli
;   iscc /DAppVersion=0.1.0 packaging\windows\lettercue.iss
; 可选：/DFileVersion=0.1.0（纯数字版本，预发布版本号需要）、/DSourceDir=…、/DOutputDir=…

#ifndef AppVersion
  #error 请用 /DAppVersion=x.y.z 指定版本
#endif
#ifndef FileVersion
  #define FileVersion AppVersion
#endif
#ifndef SourceDir
  #define SourceDir "..\..\target\release"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\target\installer"
#endif

#define AppExe "lettercue-desktop.exe"
#define AppUserModelId "LetterCue.LetterCue"
; 与 crates/desktop/src/identity.rs 的 RUNNING_MUTEX 相同。
#define AppMutex "LetterCue.Running"
; 改名前的版本（Parley、更早的 Letterdesk）持有的互斥量：从旧版本自动更新时也要等它退出。
#define LegacyAppMutex "Parley.Running,Letterdesk.Running"
; 改名前的程序文件名、开机启动项名和快捷方式名，较新的在前。
#define LegacyAppExe1 "parley-desktop.exe"
#define LegacyAppExe2 "letterdesk-desktop.exe"
#define LegacyName1 "Parley"
#define LegacyName2 "Letterdesk"

[Setup]
; 不要修改 AppId：升级和卸载靠它识别同一个程序（winget 的 ProductCode 为 {AppId}_is1）。
AppId={{6279795B-95D0-421E-A8DF-DBCD5819449A}
AppName=LetterCue
AppVersion={#AppVersion}
AppVerName=LetterCue {#AppVersion}
AppPublisher=LetterCue contributors
AppPublisherURL=https://lettercue.com
AppSupportURL=https://github.com/bryht/lettercue/issues
AppUpdatesURL=https://github.com/bryht/lettercue/releases
AppCopyright=GPL-3.0-or-later
VersionInfoVersion={#FileVersion}
VersionInfoProductName=LetterCue
VersionInfoDescription=LetterCue Setup
DefaultDirName={autopf}\LetterCue
DefaultGroupName=LetterCue
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 22H2 及以上。
MinVersion=10.0.19045
OutputDir={#OutputDir}
OutputBaseFilename=LetterCue-{#AppVersion}-x64-setup
SetupIconFile=..\..\crates\desktop\assets\lettercue.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName=LetterCue
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; LetterCue 运行时持有这个互斥量（见 crates/desktop/src/identity.rs）。安装、升级和卸载前提示用户先从托盘退出，
; 不用重启管理器关闭：关闭窗口只会缩到托盘。
AppMutex={#AppMutex},{#LegacyAppMutex}
CloseApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
english.AutoStart=Start LetterCue in the tray when I sign in to Windows
english.RemoveData=Also delete LetterCue's local data?%nThis removes the mail cache, account settings and the sign-in credentials saved in Windows Credential Manager. Cache folders you chose yourself are kept.%n%n是否同时删除 LetterCue 的本地数据？%n包括邮件缓存、账号设置，以及保存在 Windows 凭据管理器中的登录凭据。自己指定的缓存目录不会删除。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked; Check: not IsUpdate
Name: "autostart"; Description: "{cm:AutoStart}"; Flags: unchecked; Check: not IsUpdate

[Files]
Source: "{#SourceDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\lettercue.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[InstallDelete]
; 改名前的程序文件和开始菜单快捷方式。
Type: files; Name: "{app}\{#LegacyAppExe1}"
Type: files; Name: "{app}\parley.exe"
Type: files; Name: "{autoprograms}\{#LegacyName1}.lnk"
Type: files; Name: "{app}\{#LegacyAppExe2}"
Type: files; Name: "{app}\letterdesk.exe"
Type: files; Name: "{autoprograms}\{#LegacyName2}.lnk"

[Icons]
Name: "{autoprograms}\LetterCue"; Filename: "{app}\{#AppExe}"; AppUserModelID: "{#AppUserModelId}"; Comment: "LetterCue"
Name: "{autodesktop}\LetterCue"; Filename: "{app}\{#AppExe}"; AppUserModelID: "{#AppUserModelId}"; Tasks: desktopicon

[UninstallDelete]
; 升级改名前的安装时重建的桌面快捷方式（见 MigrateLegacyInstall），不在本次安装的记录中。
Type: files; Name: "{autodesktop}\LetterCue.lnk"

[Registry]
; 与程序中“开机时启动”写入的值相同（crates/desktop/src/tray.rs），托盘菜单可以照常开关。
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "LetterCue"; ValueData: """{app}\{#AppExe}"" --hidden"; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,LetterCue}"; Flags: nowait postinstall skipifsilent

[Code]
var
  Updating: Boolean;
  { 升级的是改名前的安装（安装目录中有旧程序）。 }
  LegacyInstall: Boolean;
  { 删掉了指向旧程序的桌面快捷方式，装完后重建。 }
  LegacyDesktopIcon: Boolean;

function HasParam(const Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then
    begin
      Result := True;
      Exit;
    end;
end;

function IsUpdate: Boolean;
begin
  Result := Updating;
end;

{ 自动更新：程序启动安装包后才退出，最多等 60 秒。InitializeSetup 在 AppMutex 检查之前运行。 }
function InitializeSetup: Boolean;
var
  Waited: Integer;
begin
  Updating := HasParam('/LDUPDATE');
  if Updating then
  begin
    Waited := 0;
    while CheckForMutexes('{#AppMutex},{#LegacyAppMutex}') and (Waited < 60000) do
    begin
      Sleep(250);
      Waited := Waited + 250;
    end;
  end;
  Result := True;
end;

{ 升级改名前的安装时，旧的桌面快捷方式指向将被删除的旧程序：先删掉，装完后重建。 }
procedure RemoveLegacyDesktopIcons;
var
  I: Integer;
  Name: String;
begin
  for I := 0 to 2 do
  begin
    case I of
      0: Name := ExpandConstant('{autodesktop}\{#LegacyName1}.lnk');
      1: Name := ExpandConstant('{autodesktop}\{#LegacyName2}.lnk');
    else
      Name := ExpandConstant('{autodesktop}\LetterCue.lnk');
    end;
    if FileExists(Name) and DeleteFile(Name) then
      LegacyDesktopIcon := True;
  end;
end;

{ 装完后把桌面快捷方式和开机启动项改为指向新程序。更新时不重新选择任务，不能靠 [Icons] 和 [Registry]。 }
procedure MigrateLegacyInstall;
var
  Run, Exe, Value, Legacy: String;
  I: Integer;
begin
  Exe := ExpandConstant('{app}\{#AppExe}');
  if LegacyDesktopIcon and not FileExists(ExpandConstant('{autodesktop}\LetterCue.lnk')) then
    CreateShellLink(ExpandConstant('{autodesktop}\LetterCue.lnk'), 'LetterCue', Exe, '', ExpandConstant('{app}'), '', 0, SW_SHOWNORMAL);
  Run := 'Software\Microsoft\Windows\CurrentVersion\Run';
  for I := 1 to 2 do
  begin
    if I = 1 then
      Legacy := '{#LegacyName1}'
    else
      Legacy := '{#LegacyName2}';
    if RegQueryStringValue(HKCU, Run, Legacy, Value) then
    begin
      RegDeleteValue(HKCU, Run, Legacy);
      RegWriteStringValue(HKCU, Run, 'LetterCue', '"' + Exe + '" --hidden');
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  { ssInstall 在 [InstallDelete] 删除旧程序、[Icons] 创建快捷方式之前。 }
  if CurStep = ssInstall then
  begin
    LegacyInstall := FileExists(ExpandConstant('{app}\{#LegacyAppExe1}')) or
      FileExists(ExpandConstant('{app}\{#LegacyAppExe2}'));
    if LegacyInstall then
      RemoveLegacyDesktopIcons;
  end;
  if (CurStep = ssPostInstall) and LegacyInstall then
    MigrateLegacyInstall;
end;

{ 自动更新结束（成功或失败）后重新打开 LetterCue。 }
procedure DeinitializeSetup;
var
  Exe, Params: String;
  ResultCode: Integer;
begin
  if not Updating then
    Exit;
  Exe := ExpandConstant('{param:LDRELAUNCH|}');
  { 从改名前的版本更新时，传入的旧程序已被删除，改为打开新程序。 }
  if (Exe <> '') and not FileExists(Exe) and LegacyInstall then
    Exe := ExpandConstant('{app}\{#AppExe}');
  if (Exe = '') or not FileExists(Exe) then
    Exit;
  Params := '';
  if HasParam('/LDHIDDEN') then
    Params := '--hidden';
  Exec(Exe, Params, '', SW_SHOWNORMAL, ewNoWait, ResultCode);
end;

{ 删除程序文件前：取消开机启动；交互卸载时询问是否删除本地数据（静默卸载保留数据）。 }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Params: String;
  ResultCode: Integer;
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  Params := '--uninstall-cleanup';
  if not UninstallSilent and
     (MsgBox(CustomMessage('RemoveData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    Params := Params + ' --remove-data';
  Exec(ExpandConstant('{app}\{#AppExe}'), Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;
