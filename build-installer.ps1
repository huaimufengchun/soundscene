param([string]$CompilerPath = (Join-Path $PSScriptRoot '.tools\innosetup\ISCC.exe'))
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $CompilerPath)) {
    throw '需要 Inno Setup 7 编译器。请通过 -CompilerPath 指定 ISCC.exe 路径。'
}
$payload = Join-Path $PSScriptRoot 'dist\InstallerPayload'
$localSdk = Join-Path $PSScriptRoot '.tools\dotnet\dotnet.exe'
$sdk = if (Test-Path -LiteralPath $localSdk) { $localSdk } else { 'dotnet' }
& $sdk publish (Join-Path $PSScriptRoot 'src\SoundScene\SoundScene.csproj') -c Release -r win-x64 --self-contained false -o $payload
if ($LASTEXITCODE -ne 0) { throw '分享版程序构建失败。' }
$version = [Reflection.AssemblyName]::GetAssemblyName((Join-Path $payload 'SoundScene.dll')).Version.ToString(3)
$required = @('SoundScene.exe', 'SoundScene.dll', 'SoundScene.deps.json', 'SoundScene.runtimeconfig.json',
    'NAudio.Core.dll', 'NAudio.Wasapi.dll', 'Assets\NAudio-LICENSE.txt', 'LICENSE', 'THIRD_PARTY_NOTICES.md')
foreach ($name in $required) {
    if (-not (Test-Path -LiteralPath (Join-Path $payload $name) -PathType Leaf)) {
        throw "发布文件缺失：$name。请先运行 .\build.ps1 -Publish。"
    }
}
$runtime = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'installer\runtime.json') -Raw | ConvertFrom-Json
$cache = Join-Path $PSScriptRoot '.tools\installer'
New-Item -ItemType Directory -Force -Path $cache | Out-Null
$runtimeFile = Join-Path $cache $runtime.fileName
if (-not (Test-Path -LiteralPath $runtimeFile)) {
    Invoke-WebRequest -Uri $runtime.url -OutFile $runtimeFile
}
if ((Get-FileHash -LiteralPath $runtimeFile -Algorithm SHA512).Hash -ine $runtime.sha512) {
    throw '运行库 SHA-512 校验失败，请重新获取微软官方安装文件。'
}
$signature = Get-AuthenticodeSignature -LiteralPath $runtimeFile
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'Microsoft Corporation') {
    throw '运行库微软数字签名校验失败。'
}
$output = Join-Path $PSScriptRoot 'dist\Share'
New-Item -ItemType Directory -Force -Path $output | Out-Null
& $CompilerPath /Q "/DPayloadDir=$payload" "/DRuntimeFile=$runtimeFile" "/DOutputDir=$output" "/DAppVersion=$version" (Join-Path $PSScriptRoot 'installer\SoundScene.iss')
if ($LASTEXITCODE -ne 0) { throw '安装包编译失败。' }
$setup = Join-Path $output "SoundScene-Setup-$version-win-x64.exe"
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'installer\ShareREADME.txt') -Destination (Join-Path $output '使用说明.txt') -Force
$manifest = [ordered]@{
    BuiltAt = (Get-Date).ToString('o')
    Installer = (Get-Item -LiteralPath $setup).Name
    AppVersion = $version
    MinimumWindowsBuild = 14393
    InstallerSha256 = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash
    Runtime = $runtime
    RuntimeSignature = $signature.Status.ToString()
    Files = @($required | ForEach-Object {
        [ordered]@{ Name = $_; Sha256 = (Get-FileHash -LiteralPath (Join-Path $payload $_) -Algorithm SHA256).Hash }
    })
}
$manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $output 'release-manifest.json') -Encoding utf8
Get-Item -LiteralPath $setup | Select-Object FullName, Length
