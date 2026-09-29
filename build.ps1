param([switch]$Publish)
$ErrorActionPreference = 'Stop'
$localSdk = Join-Path $PSScriptRoot '.tools\dotnet\dotnet.exe'
$sdk = if (Test-Path -LiteralPath $localSdk) { $localSdk } else { 'dotnet' }
$project = Join-Path $PSScriptRoot 'src\SoundScene\SoundScene.csproj'
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_NOLOGO = '1'
if ($Publish) {
    & $sdk publish $project -c Release -r win-x64 --self-contained false -o (Join-Path $PSScriptRoot 'dist\SoundScene')
} else {
    & $sdk build $project -c Release
}
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
