$ErrorActionPreference = 'Stop'
$executable = Join-Path $PSScriptRoot 'dist\SoundScene\SoundScene.exe'
if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
    throw '请先运行 .\build.ps1 -Publish，生成声景程序。'
}
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$command = '"' + $executable + '" /background'
$registryArguments = @{
    hDefKey = [uint32]2147483651 # HKEY_USERS
    sSubKeyName = "$sid\Software\Microsoft\Windows\CurrentVersion\Run"
    sValueName = 'SoundScene'
}

# 通过系统注册表提供程序写入，避免工具进程的注册表隔离视图造成假成功。
$write = Invoke-CimMethod -Namespace root/default -ClassName StdRegProv -MethodName SetStringValue `
    -Arguments ($registryArguments + @{sValue = $command})
if ($write.ReturnValue -ne 0) {
    throw "系统启动项写入失败，返回码：$($write.ReturnValue)"
}
$read = Invoke-CimMethod -Namespace root/default -ClassName StdRegProv -MethodName GetStringValue `
    -Arguments $registryArguments
$entries = @(Get-CimInstance Win32_StartupCommand | Where-Object {
    $_.Name -eq 'SoundScene' -and $_.Command -eq $command -and $_.Location -like "*$sid*"
})
if ($read.ReturnValue -ne 0 -or $read.sValue -ne $command -or $entries.Count -ne 1) {
    throw '未能从 Windows 系统侧确认启动项，请检查注册表权限。'
}
$entries | Select-Object Name, Command, Location, User
