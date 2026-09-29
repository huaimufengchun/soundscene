<div align="center">

# 声景 · SoundScene

**工作用音箱，游戏戴耳机。用麦克风时，让音箱安静。**

[简体中文](README.zh-CN.md) · [English](README.md)

![Windows 桌面应用](https://img.shields.io/badge/Windows-desktop-0078D4)
![.NET 10](https://img.shields.io/badge/.NET-10-512BD4)
[![开源协议：Unlicense](https://img.shields.io/badge/license-Unlicense-3867F4)](LICENSE)

一个原生 Windows 音频场景面板，把常用设备放在顺手的位置。

<img src="docs/images/panel.png" alt="声景实际界面：工作与游戏场景、输出音量、麦克风状态和自动静音开关" width="422">

*实际软件截图。图中设备仅为示例，你可以在设置中选择自己的设备。*

</div>

## 为什么做声景？

工作时想用音箱，玩游戏时想换耳机，开始语音输入时又希望音箱自动安静。声景把这些日常操作放进一个小面板，提供全局快捷键，也尝试接入 Windows 原生喇叭入口，减少反复打开系统设置的步骤。

**声景**，就是为每个使用场景准备一套声音设置。英文名 **SoundScene** 取自 Sound + Scene。

## 功能

| 功能 | 具体行为 |
| --- | --- |
| 工作 / 游戏场景 | 同时切换 Windows 三种默认音频角色；进入游戏时，额外静音你指定的工作音箱。 |
| 按场景选择麦克风 | 默认保留当前麦克风，也可以分别指定输入设备。 |
| 录音时自动安静 | 工作输出下，检测到应用开始音频捕获后临时静音音箱，捕获结束后恢复原静音状态。 |
| 原生喇叭入口 | 能定位系统音量按钮时，点击喇叭打开声景；按住 Shift 点击仍打开系统面板。 |
| 全局快捷键 | 不离开当前应用就能切换场景或打开面板。 |
| 静默启动 | 可选择登录 Windows 后后台运行，只保留一个常驻实例。 |
| 本地运行 | 应用无账号、云服务、遥测或音频上传，不增加驱动和虚拟声卡。 |

**当前为早期预览版本。** 软件和安装器界面目前为简体中文，文档提供中英两版；尚未实现英文界面。

## 系统兼容性

| 系统 | 当前状态 |
| --- | --- |
| Windows 11 x64 | 已完成本地构建、规则测试及部分硬件和界面检查；原生喇叭点击尚未完成端到端体验验收。 |
| Windows 10 x64，1607 / Build 14393 及以上 | 已加入兼容代码并放开安装门槛。**Win10 实际安装、任务栏点击、音频行为和登录启动仍未实测。** |
| Windows x86 / ARM64、Windows 7 / 8、macOS、Linux | 当前安装包不支持。 |

允许安装不等于已验证兼容。微软对 .NET 的支持还取决于 Windows 版本、版本类型与生命周期，见 [.NET 10 官方系统支持矩阵](https://github.com/dotnet/core/blob/main/release-notes/10.0/supported-os.md)。详细验证范围见 [VALIDATION.md](VALIDATION.md)。

## 开始使用

1. 从 [Releases](https://github.com/huaimufengchun/soundscene/releases) 下载 Windows x64 安装包，或[从源码构建](#从源码构建)。
2. 安装并打开声景。安装器检查 **.NET 10 Desktop Runtime x64**；缺少时运行包内的微软官方运行库安装程序，补装可能需要管理员授权。取消或失败时不会继续安装声景。
3. 点击齿轮，打开「设备与偏好」。
4. 为「工作」选择音箱，为「游戏」选择耳机。两者需要是不同的输出设备；麦克风可保持当前选择，然后保存。
5. 使用下方快捷键，或者在接入成功时点击任务栏喇叭。

安装时可选择「登录 Windows 后静默运行声景」。已有运行库时，声景按当前用户安装。运行库检查不会额外增加常驻后台进程。

### 日常操作

| 操作 | 效果 |
| --- | --- |
| `Alt + Shift + 1` | 切换工作场景 |
| `Alt + Shift + 2` | 切换游戏场景 |
| `Alt + Shift + A` | 打开 / 收起面板 |
| 点击原生喇叭 | 接入成功时打开 / 收起声景 |
| `Shift` + 点击喇叭 | 打开 Windows 原来的音量面板 / 快速设置 |
| 齿轮按钮 | 设备、原生入口、登录启动及退出 |

请点击**喇叭图标本身**。Windows 11 旁边的 Wi-Fi 区域不在声景的点击范围内。无法定位系统音量按钮时，声景会显示独立托盘图标作为备用入口。再次运行程序会唤出已有实例。

## 自动静音怎样工作？

声景观察 Windows WASAPI 捕获会话的活动状态。工作输出正在使用且出现捕获会话时，临时静音该输出；所有观察到的捕获会话停止约 0.9 秒后，恢复之前的静音状态。正常使用时不读取音频样本，也不改变音量数值。

它检测的是**麦克风被使用，而不是你是否说话**。某些应用会持续占用捕获会话，即使你保持安静，音箱也可能一直静音。各语音输入软件的开始 / 停止行为尚未逐一验证。你可以关闭自动静音，或使用面板上的静音按钮手动覆盖。

临时静音前会保存恢复记录，正常退出或下次启动时尝试恢复。强制结束进程可能让音箱保持静音，重新启动声景后会尝试恢复；原本已静音的音箱不会因自动静音结束而被取消静音。

## Windows 集成与边界

程序通过 UI Automation 定位音量按钮，再用鼠标钩子接管它的左键点击。不替换系统文件，也不向 Explorer 注入 DLL。关闭原生喇叭入口或退出后，点击恢复系统行为。这个入口并非 Windows 官方快速设置扩展，系统更新后可能需要调整任务栏定位。

音频访问通过 NAudio 使用 Windows Core Audio。设置默认设备依赖非公开 `PolicyConfig` COM 接口，代码集中在 `AudioEngine.cs`。单独绑定某个设备的应用可能不跟随系统默认输出变化，因此游戏模式会明确静音你配置的工作音箱。

其他品牌的设备也可以在设置中选择。目前初始自动匹配和部分旧托盘文案仍使用 EDIFIER / HyperX，这些名称不是硬件限制。

## 从源码构建

需要 Windows x64 和 [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0)。制作安装包另外需要 [Inno Setup 7](https://jrsoftware.org/isdl.php)。

```powershell
git clone https://github.com/huaimufengchun/soundscene.git
cd soundscene
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Publish
.\dist\SoundScene\SoundScene.exe
```

脚本优先使用 `.tools/dotnet/dotnet.exe`，否则使用 PATH 中的 `dotnet`。发布结果依赖 .NET 桌面运行库。如果已有同目录发布版正在运行，重新构建前先退出它。

制作离线安装包（请按实际安装位置修改编译器路径）：

```powershell
powershell -ExecutionPolicy Bypass -File .\build-installer.ps1 `
  -CompilerPath 'C:\Program Files (x86)\Inno Setup 7\ISCC.exe'
```

脚本将源码发布到 `dist/InstallerPayload`，在 `dist/Share` 生成安装包和 SHA-256 清单。首次构建会下载固定版本的微软运行库，并校验 SHA-512 和微软数字签名；版本与下载地址在 [installer/runtime.json](installer/runtime.json)。源码仓库不包含开发 SDK、编译器、缓存或个人配置。

### 验证

```powershell
New-Item -ItemType Directory -Force artifacts | Out-Null
$app = Join-Path $PWD 'dist\SoundScene\SoundScene.exe'
$report = Join-Path $PWD 'artifacts\self-test.json'
Start-Process -FilePath $app -ArgumentList "--self-test `"$report`"" -Wait
Get-Content -LiteralPath $report
```

`--self-test` 执行 13 项模拟音频规则检查，不切换真实设备。`--diagnose <报告绝对路径>` 只读取音频设备和任务栏结构。诊断报告可能包含设备名称与进程信息，公开提交前请先检查。

`--test-audio` 专用于 **EDIFIER / HyperX 硬件组合**，会改变真实设备默认角色与静音状态，并短暂打开捕获、丢弃样本。测试在 `finally` 中尝试恢复原状态；仅在设备匹配且常驻声景已经退出时运行。安装器测试命令与实际验证范围见 [VALIDATION.md](VALIDATION.md)。

## 数据与启动

配置、本地日志及静音恢复记录保存在 `%LOCALAPPDATA%\SoundScene`。日志单文件约 1 MB 后轮换，仅保留在本地；安装包不携带个人配置和日志。

登录启动使用当前用户的 Windows `Run` 项和 `/background` 参数。便携构建启用启动后应保持文件夹位置不变。可选脚本 [enable-startup.ps1](enable-startup.ps1) 会为 `dist/SoundScene` 写入并验证启动项。

卸载时先在设置中退出声景，再从 Windows 应用管理中卸载。个人设置及共享 .NET 运行库会保留。

## 源码与贡献

| 路径 | 内容 |
| --- | --- |
| `src/SoundScene/` | 完整 WPF 界面、音频后端、场景规则、任务栏入口和诊断源码 |
| `installer/` | 安装器源码、运行库检测、测试和固定运行库信息 |
| `build.ps1`、`build-installer.ps1` | 应用及安装包构建脚本 |
| `docs/images/` | 软件预览图 |
| `VALIDATION.md` | 验证方法、已验证范围与待验证项 |

欢迎通过 [Issues](https://github.com/huaimufengchun/soundscene/issues) 或 Pull Request 反馈与贡献。请说明 Windows 版本及内部版本号、复现步骤，以及托盘与快捷键能否使用。修改代码后请运行规则测试，并说明实际完成的硬件验证范围。

## 开源协议

声景原创代码、文档与美术资源采用 [Unlicense](LICENSE)：允许自由使用、修改、分发、销售，也可用于商业或闭源项目，声景本身不附加强制署名要求。软件不提供担保。

第三方组件保留原有许可。例如分发 NAudio 时仍须保留其 MIT 版权与许可声明。详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
