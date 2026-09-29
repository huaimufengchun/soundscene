function RuntimeLineMatches(const Line, FrameworkName: String): Boolean;
var
  Prefix, VersionText: String;
  Space: Integer;
  Version: Int64;
begin
  Result := False;
  Prefix := FrameworkName + ' ';
  if Pos(Prefix, Line) <> 1 then Exit;
  VersionText := Copy(Line, Length(Prefix) + 1, Length(Line));
  Space := Pos(' ', VersionText);
  if Space = 0 then Exit;
  VersionText := Copy(VersionText, 1, Space - 1);
  Result := (Pos('10.', VersionText) = 1) and StrToVersion(VersionText, Version);
end;

function CompatibleRuntimes(const Lines: TArrayOfString): Boolean;
var
  I: Integer;
  Core, Desktop: Boolean;
begin
  Core := False;
  Desktop := False;
  for I := 0 to GetArrayLength(Lines) - 1 do begin
    Core := Core or RuntimeLineMatches(Lines[I], 'Microsoft.NETCore.App');
    Desktop := Desktop or RuntimeLineMatches(Lines[I], 'Microsoft.WindowsDesktop.App');
  end;
  Result := Core and Desktop;
end;

function DesktopRuntimeReady: Boolean;
var
  Root, Host: String;
  ExitCode: Integer;
  Output: TExecOutput;
begin
  Result := False;
  { Query the x64 installation, independent of PATH and x86/ARM runtimes. }
  if not RegQueryStringValue(HKLM64, 'SOFTWARE\dotnet\Setup\InstalledVersions\x64', 'InstallLocation', Root) then
    Root := ExpandConstant('{commonpf64}\dotnet');
  Host := AddBackslash(Root) + 'dotnet.exe';
  if not FileExists(Host) then Exit;
  try
    if ExecAndCaptureOutput(Host, '--list-runtimes', '', SW_HIDE, ewWaitUntilTerminated, ExitCode, Output) then
      Result := (ExitCode = 0) and not Output.Error and CompatibleRuntimes(Output.StdOut);
  except
    Log(GetExceptionMessage);
  end;
  if Result then Log('Compatible x64 .NET 10 Desktop Runtime detected: ' + Host)
  else Log('Compatible x64 .NET 10 Desktop Runtime was not detected.');
end;
