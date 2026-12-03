# 声景

工作用音箱，游戏用耳机。声景把这两套设备放进 Windows 任务栏的一个小面板。开启自动静音后，在工作模式下使用麦克风，音箱会暂时静音，录音结束后恢复原来的状态。

**[下载声景 0.2.5 便携版（64 位 Windows）](https://github.com/huaimufengchun/soundscene/releases/download/v0.2.5/SoundScene-0.2.5-win-x64.zip)**

## 使用方法

解压到固定文件夹，双击 `SoundScene.exe`（约 422 KiB）。在「设备与偏好」里给「工作」选音箱、给「游戏」选耳机，然后保存。

点任务栏喇叭打开竖向面板，点面板外的空白处即可收起。想让声景在登录 Windows 后自动运行，在「设备与偏好」勾选「开机自启动」并保存。

| 快捷键 | 操作 |
| --- | --- |
| `Alt + Shift + 1` | 切换到工作音箱 |
| `Alt + Shift + 2` | 切换到游戏耳机 |
| `Alt + Shift + A` | 打开或收起面板 |

<details>
<summary>从源码编译</summary>

在 64 位 Windows 上安装 Rust 的 MSVC 工具链、微软 C++ 生成工具和 Windows SDK，在仓库根目录运行以下命令。

```powershell
cargo build --manifest-path native/Cargo.toml --release --locked
```

编译完成后，打开 `native/target/release/SoundScene.exe`。

</details>
