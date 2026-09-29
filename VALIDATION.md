# Validation / 验证记录

This document separates observed results from compatibility goals. A successful build or simulated test does not prove taskbar or audio behavior on another Windows installation.

本文区分实际验证结果与兼容目标。构建成功、模拟测试通过，并不能证明其他 Windows 安装环境的任务栏或音频行为。

## Open-source preview checks — 2026-09-30

Host: Windows 11 x64, build 26300. Application version: 0.1.1. SDK: .NET 10.0.100. Installer compiler: Inno Setup 7.1.0.

| Check / 检查 | Result / 结果 |
| --- | --- |
| Release publish and offline installer build / 发布与安装包构建 | Passed / 通过 |
| Simulated scene and mute rules / 模拟场景与静音规则 | 13 passed / 13 项通过 |
| Clean source export build and rule checks / 干净源码导出构建与规则测试 | Passed; 13 rules passed / 构建通过，13 项规则通过 |
| Runtime matching rules / 运行库匹配规则 | 7 passed / 7 项通过 |
| Installer read-only runtime probe / 安装器只读检测 | `runtime-ready` on this host / 本机已有运行库 |
| Installer and payload checksums / 安装包与文件校验 | Matched generated manifest / 与生成的清单一致 |
| License packaging / 许可打包 | Project license, third-party notices, and NAudio notice included / 已包含项目与第三方许可 |

Sanitized rule reports are included in [docs/validation/self-test.json](docs/validation/self-test.json) and [docs/validation/runtime-rules.txt](docs/validation/runtime-rules.txt). Local device diagnostics, logs, account information, and configuration are excluded.

## Earlier local observations / 此前本机验证

- **2026-09-24, Windows 11:** EDIFIER / HyperX hardware checks exercised output-role switching, speaker mute, microphone preservation, live WASAPI capture detection, and restoration. Work/Game panel actions and global shortcuts were exercised. These observations concern the earlier build and that hardware combination.
- **2026-09-27, Windows 11:** a resident process launched by Explorer after login was observed for the original local deployment. This does not verify login startup for the new installer on a clean machine.
- **2026-09-29, Windows 11:** setup detected a running SoundScene instance and stopped without overwriting it; the resident process and startup command remained in place.

此前硬件、登录启动与安装保护检查均发生在同一开发者的 Win11 环境，不能扩大为所有设备、所有系统版本或新安装环境的保证。

## Not yet verified / 待验证

- **Windows 10:** real installation, taskbar clicking, device switching, automatic quiet, and login startup.
- **Native speaker entry:** discovery and hook connection were observed on Windows 11; final end-to-end click acceptance remains incomplete. Taskbar variants and Windows updates can change behavior.
- **Fresh-machine setup:** actual missing-runtime installation, administrator cancellation, reboot-required handling, and uninstall have not all been exercised on a clean VM.
- **Voice-input apps:** capture detection is tested; individual applications' microphone-session lifecycles have not been exhaustively tested.
- **Resource usage:** earlier short samples are not a long-duration idle benchmark or a performance guarantee.

Win10 真机验证、完整原生入口体验、新机安装各分支、不同语音输入应用以及长期性能验证仍待补齐。允许安装不等于实测通过。

## Reproduce rule checks / 重现规则测试

Build with `build.ps1 -Publish`, then run:

```powershell
New-Item -ItemType Directory -Force artifacts | Out-Null
$app = Join-Path $PWD 'dist\SoundScene\SoundScene.exe'
$report = Join-Path $PWD 'artifacts\self-test.json'
$process = Start-Process -FilePath $app -ArgumentList "--self-test `"$report`"" -Wait -PassThru
if ($process.ExitCode -ne 0) { throw 'Self-test failed' }
$result = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
if ($result.Passed -ne 13) { throw 'Expected 13 passing rules' }
$result
```

These checks use fake audio devices and do not switch real hardware. They cover switching all output roles, microphone preservation, missing-device rejection, rollback, capture delay, previously muted output, game capture, disabling automatic quiet, manual override, crash recovery, external unmute, and changing the active output.

这些检查使用模拟设备，不切换真实硬件。覆盖三种默认输出角色、保留麦克风、设备缺失、失败回滚、静音恢复延迟、原静音状态、游戏录音、关闭自动静音、手动覆盖、崩溃恢复、外部取消静音及输出变化。

## Installer runtime tests / 安装器运行库测试

Adjust the compiler path for your installation:

```powershell
$compiler = 'C:\Program Files (x86)\Inno Setup 7\ISCC.exe'
& $compiler /Q .\installer\RuntimeCheckTests.iss
if ($LASTEXITCODE -ne 0) { throw 'Compilation failed' }
$report = Join-Path $PWD 'artifacts\runtime-rules.txt'
$test = Join-Path $PWD 'artifacts\installer-tests\runtime-check-tests.exe'
$process = Start-Process -FilePath $test -ArgumentList "/REPORT=`"$report`" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -Wait -PassThru
Get-Content -LiteralPath $report
```

Expected report: `Passed=7`, followed by `Machine=runtime-ready` or `Machine=runtime-missing`. The harness intentionally cancels setup after writing the report and exits **1**; a report with seven passing cases is required to distinguish success from another setup failure.

Rules accept stable .NET 10 Core + Desktop together and reject Core-only, Desktop-only, .NET 8, .NET 11-only, preview versions, and empty runtime lists. The host status is informational and varies by machine.

For a built installer, `/CHECKONLY="<absolute-report-path>" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART` performs the same read-only host probe. It writes `runtime-ready` or `runtime-missing`, intentionally exits **1**, and does not install or change startup.

测试器与 `/CHECKONLY` 模式都在写完报告后主动取消安装，退出码为 **1** 属于预期；必须同时核对报告，不能只根据退出码判断。两种状态分别表示本机运行库已就绪或缺失，不代表实际补装分支已验证。

## Hardware checks / 硬件检查

`--test-audio` requires the EDIFIER / HyperX devices used by the original test setup. It changes real defaults and mute states, briefly opens capture, discards all samples, and attempts restoration in `finally`. Exit the resident app first. This is not a universal or passive diagnostic.

`--diagnose` is read-only, but its output can contain device identifiers and process information. Review or redact reports before posting them publicly.

真实硬件测试会影响当前音频状态，仅适用于对应设备组合；只读诊断则可能包含设备标识与进程信息，公开前请检查。
