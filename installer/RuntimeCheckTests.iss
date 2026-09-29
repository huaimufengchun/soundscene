[Setup]
AppId=SoundScene.RuntimeCheck.Tests
AppName=SoundScene Runtime Check Tests
AppVersion=1.0
DefaultDirName={tmp}\SoundSceneUnused
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
CreateUninstallRegKey=no
Uninstallable=no
OutputDir=..\artifacts\installer-tests
OutputBaseFilename=runtime-check-tests

[Code]
#include "RuntimeCheck.iss"

function InitializeSetup: Boolean;
var
  Lines: TArrayOfString;
  Report: String;
  Passed: Integer;
begin
  Passed := 0;
  SetArrayLength(Lines, 2);
  Lines[0] := 'Microsoft.NETCore.App 10.0.9 [C:\Program Files\dotnet\shared\Microsoft.NETCore.App]';
  Lines[1] := 'Microsoft.WindowsDesktop.App 10.0.9 [C:\Program Files\dotnet\shared\Microsoft.WindowsDesktop.App]';
  if not CompatibleRuntimes(Lines) then RaiseException('Stable .NET 10 must pass');
  Passed := Passed + 1;
  Lines[1] := '';
  if CompatibleRuntimes(Lines) then RaiseException('Core without Desktop must fail');
  Passed := Passed + 1;
  Lines[0] := 'Microsoft.WindowsDesktop.App 10.0.9 [C:\dotnet]';
  if CompatibleRuntimes(Lines) then RaiseException('Desktop without Core must fail');
  Passed := Passed + 1;
  Lines[0] := 'Microsoft.NETCore.App 8.0.20 [C:\dotnet]';
  Lines[1] := 'Microsoft.WindowsDesktop.App 8.0.20 [C:\dotnet]';
  if CompatibleRuntimes(Lines) then RaiseException('.NET 8 must not satisfy .NET 10');
  Passed := Passed + 1;
  Lines[0] := 'Microsoft.NETCore.App 11.0.0 [C:\dotnet]';
  Lines[1] := 'Microsoft.WindowsDesktop.App 11.0.0 [C:\dotnet]';
  if CompatibleRuntimes(Lines) then RaiseException('.NET 11 alone must not satisfy .NET 10');
  Passed := Passed + 1;
  Lines[0] := 'Microsoft.NETCore.App 10.0.0-preview.7 [C:\dotnet]';
  Lines[1] := 'Microsoft.WindowsDesktop.App 10.0.0-preview.7 [C:\dotnet]';
  if CompatibleRuntimes(Lines) then RaiseException('Preview runtime must fail');
  Passed := Passed + 1;
  SetArrayLength(Lines, 0);
  if CompatibleRuntimes(Lines) then RaiseException('Missing runtimes must fail');
  Passed := Passed + 1;
  if DesktopRuntimeReady then Report := 'runtime-ready' else Report := 'runtime-missing';
  Report := 'Passed=' + IntToStr(Passed) + #13#10 + 'Machine=' + Report + #13#10;
  if not SaveStringToFile(ExpandConstant('{param:REPORT}'), Report, False) then RaiseException('Cannot save test report');
  Result := False;
end;
