#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef RuntimeFile
  #error RuntimeFile is required
#endif
#ifndef OutputDir
  #error OutputDir is required
#endif
#ifndef AppVersion
  #error AppVersion is required
#endif

[Setup]
AppId={{0DD47281-A6B9-42D3-B47C-7CF57B52E56B}
AppName=声景
AppVersion={#AppVersion}
AppPublisher=SoundScene
AppPublisherURL=https://github.com/huaimufengchun/soundscene
AppSupportURL=https://github.com/huaimufengchun/soundscene/issues
AppUpdatesURL=https://github.com/huaimufengchun/soundscene/releases
DefaultDirName={localappdata}\Programs\SoundScene
DefaultGroupName=声景
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible and not arm64
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.14393
WizardStyle=modern
WizardSizePercent=110
SetupIconFile=..\src\SoundScene\Assets\SoundScene.ico
UninstallDisplayIcon={app}\SoundScene.exe
OutputDir={#OutputDir}
OutputBaseFilename=SoundScene-Setup-{#AppVersion}-win-x64
Compression=lzma2
SolidCompression=yes
AppMutex=Local\SoundScene.Instance
SetupMutex=SoundScene.Setup
CloseApplications=no
RestartApplications=no
InfoAfterFile=ShareREADME.txt

[Languages]
Name: "chinesesimp"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[Tasks]
Name: "startup"; Description: "登录 Windows 后静默运行声景"; GroupDescription: "运行方式："
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "快捷方式："

[Files]
Source: "{#RuntimeFile}"; DestName: "dotnet-desktop-x64.exe"; Flags: dontcopy noencryption nocompression
Source: "{#PayloadDir}\SoundScene.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\SoundScene.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\SoundScene.deps.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\SoundScene.runtimeconfig.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\NAudio.Core.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\NAudio.Wasapi.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\Assets\NAudio-LICENSE.txt"; DestDir: "{app}\Assets"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "ShareREADME.txt"; DestDir: "{app}"; DestName: "使用说明.txt"; Flags: ignoreversion

[Icons]
Name: "{group}\声景"; Filename: "{app}\SoundScene.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\声景"; Filename: "{app}\SoundScene.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "SoundScene"; ValueData: """{app}\SoundScene.exe"" /background"; Tasks: startup; Flags: uninsdeletevalue

[Run]
Filename: "{app}\SoundScene.exe"; WorkingDir: "{app}"; Description: "打开声景，选择我的音箱和耳机"; Flags: nowait postinstall skipifsilent

[Code]
#include "RuntimeCheck.iss"

var
  RuntimePage: TWizardPage;
  RuntimeText: TNewStaticText;
  RuntimeNeedsRestart: Boolean;

function InitializeSetup: Boolean;
var
  ReportPath, Status: String;
begin
  Result := True;
  { Read-only diagnostic; does not install, change startup, or close the app. }
  ReportPath := ExpandConstant('{param:CHECKONLY|}');
  if ReportPath <> '' then begin
    if DesktopRuntimeReady then Status := 'runtime-ready' else Status := 'runtime-missing';
    SaveStringToFile(ReportPath, Status + #13#10, False);
    Result := False;
  end;
end;

procedure InitializeWizard;
begin
  RuntimePage := CreateCustomPage(wpWelcome, '检查运行环境', '声景需要 .NET 10 桌面运行库（x64）。');
  RuntimeText := TNewStaticText.Create(WizardForm);
  RuntimeText.Parent := RuntimePage.Surface;
  RuntimeText.SetBounds(0, 0, RuntimePage.SurfaceWidth, ScaleY(160));
  RuntimeText.AutoSize := False;
  RuntimeText.WordWrap := True;
  if DesktopRuntimeReady then
    RuntimeText.Caption := '已检测到兼容的运行库，可以直接安装声景。'#13#10#13#10'不会重复安装运行库。安装完成后，声景可在后台持续运行。'
  else
    RuntimeText.Caption := '尚未检测到兼容的运行库。'#13#10#13#10'此安装包已附带微软官方运行库，无需另行下载。点击“安装”后会先补装运行库，Windows 可能请求管理员授权。'#13#10#13#10'安装失败或取消时，不会继续安装声景。';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExitCode: Integer;
begin
  Result := '';
  if DesktopRuntimeReady then Exit;
  ExtractTemporaryFile('dotnet-desktop-x64.exe');
  if not ShellExec('runas', ExpandConstant('{tmp}\dotnet-desktop-x64.exe'), '/install /passive /norestart', '', SW_SHOWNORMAL, ewWaitUntilTerminated, ExitCode) then begin
    Result := '运行库安装未完成。请允许微软运行库安装程序运行，再重试。';
    Exit;
  end;
  if (ExitCode <> 0) and (ExitCode <> 3010) then begin
    Result := Format('运行库安装失败或已取消（返回码 %d），尚未安装声景。', [ExitCode]);
    Exit;
  end;
  RuntimeNeedsRestart := ExitCode = 3010;
  if not DesktopRuntimeReady then begin
    NeedsRestart := RuntimeNeedsRestart;
    Result := '运行库尚未就绪。请按运行库提示处理后重新运行此安装包。';
  end;
end;

function NeedRestart: Boolean;
begin
  Result := RuntimeNeedsRestart;
end;
