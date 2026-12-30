<p align="center">
  <img src="assets/branding/app-icon.png" alt="MewSynthVX" width="104" height="104">
</p>

# MewSynthVX

MewSynthVX 是一款用 Rust 与 egui 构建的歌声与乐器合成编辑器，提供独立应用、VST3 乐器和 ARA2 插件。项目由 [Morpheus799](https://github.com/Morpheus799) 独立维护，基于 [ItsPoofy/RynthVX](https://github.com/ItsPoofy/rynthvx) 1.5.0 开发。

[下载](https://github.com/Morpheus799/MewSynthVX/releases) · [资源配置](#资源与配置) · [编译与运行](#编译与运行) · [English](README.md) · [上游中文 README](https://github.com/ItsPoofy/rynthvx/blob/master/README.zh-CN.md) · [上游英文 README](https://github.com/ItsPoofy/rynthvx/blob/master/README.md)

## 相比上游 1.5.0 的改进

- **SV1 AI 声库兼容**。支持 G5d 时长模型（`_pdcnv0` 至 `_pdcnv2`）、`_f0ds3b` 基频模型、`_ddsf3c` 双轴采样和 NHNTV1 声码器。按声码器的谐波因子数量选择控制通道。
- **发音与连音**。原生 SV1 与 G5d 共用延音分配和帧边界计算，先按音素类别分配时长，再应用每个音素的缩放值。缺失音素会保留回退标记，便于定位发音问题。
- **旧工程导入**。打开 SV1 工程时一次确认转换。转换会调整音高和张力，重置 AI 重录与音素力度。首次保存需要另选文件，保留原工程。其他低版本工程的版本提示可在编辑器设置中恢复。
- **旧词典导出**。按各词典实际引用的声库判断转换需求。只使用旧音素体系时可直接导出，声库缺失或同一词典混用多代声库时保留原始标记。
- **内置音素表**。提供 `clf-data` 和 `clf-data2` 的部分数据作为后备。优先读取用户配置的资源，缺少适用资源时再使用内置数据。
- **独立安装与更新**。使用 MewSynthVX 的安装目录、插件标识、配置和默认渲染缓存。更新来自本项目的 GitHub Releases。

## 安装与更新

从 [MewSynthVX Releases](https://github.com/Morpheus799/MewSynthVX/releases) 选择对应平台的文件。使用插件前请关闭宿主软件。

| 平台 | 下载文件 | 用法 |
| --- | --- | --- |
| Windows x64 便携版 | `MewSynthVX-windows-x86_64-portable.zip` | 完整解压后启动 `MewSynthVX.exe`。仅含独立编辑器，不注册文件关联 |
| Windows x64 安装版 | `MewSynthVX-windows-x86_64.exe` | 可选编辑器和插件。安装编辑器时注册 `.rvp` 打开方式，保留已有默认应用。插件安装到 `%CommonProgramFiles%\VST3` |
| macOS（Apple 芯片） | `MewSynthVX-macos-arm64.pkg` | 在“自定”中选择组件。插件位于 `~/Library/Audio/Plug-Ins/VST3` |

Linux x64 和 Intel Mac 安装包仍可从 [v1.5.0-mew](https://github.com/Morpheus799/MewSynthVX/releases/tag/v1.5.0-mew) 下载。后续版本请按下方的 [Linux](#linux) 或 [macOS](#macos) 说明自行编译。Linux 插件需要支持 X11 的宿主。

Windows 和 macOS 安装包没有开发者签名。独立编辑器每 24 小时检查一次更新，也可使用 **帮助 → 检查更新**。安装版会校验安装包的 SHA-256，再执行更新并重启。便携版请下载新 ZIP，关闭编辑器后完整解压。便携版和安装版都使用下方的用户配置目录。

MewSynthVX 插件使用独立的类标识。已有 DAW 工程如果使用 RynthVX 插件，请保留原插件。要迁移到 MewSynthVX，可先用原插件导出工程，再用新插件打开。

## 资源与配置

请自行提供声库、乐器库和所需的附加模型。部分新声库仍需要单独的 `phoneme-table.tsv` 或时长模型。首次启动时，设置向导会引导您添加已有资源。

在 Windows 上，向导会自动检测已支持的安装目录，并让您选择资源使用方式：

- **从当前文件夹直接读取：** 保留资源在原位置不变，仅将其路径添加到 MewSynthVX。
- **复制到 MewSynthVX：** 将资源复制到 MewSynthVX 的托管库目录中，即使移除原安装位置也能继续使用。

您也可以跳过向导，之后随时在 **设置 → 资源**（**Settings → Resources**）中配置。在 Linux 和 macOS 上请在该页面手动添加资源目录（目前自动安装检测仅支持 Windows）。

### 添加声库与乐器库

- 若要原地读取现有库文件，请在 **声库**（**Voices**）或 **乐器**（**Instruments**）下点击 **+ 添加文件夹**。请保持原目录可访问，外部改动后点击 **重新扫描**。
- 若要复制安装，可点击 **打开产品管理器 ↗**，将声库/乐器压缩包或文件夹拖入产品管理器窗口。
- 对于现代声库与乐器库，请保留完整的 ID 目录，保持 `<id>/<revision>/*.dnni` 结构及随附元数据完整。

### R2 传统合成

**使用传统合成引擎时，请使用 R2 声库的原版传统版本。** 为 R3 重新打包的 R2 声库会改为走当前引擎的兼容模式。最终启用哪套合成引擎取决于您加载的声库版本。

### 配套资源

- **音素数据：** 在 **设置 → 资源 → 音素数据** 下添加数据目录或其安装根目录，检测到的数据格式会显示在对应来源旁。不同代声库可能需要不同的音素数据。
- **房间混响效果：** 在 **设置 → 资源 → 乐器 → 房间效果包（Room Pack）** 中选择您的 `.drirpack` 文件。

安装可选组件（如本地性能/辅助模块）时，请保留其 `models` 子目录结构并重启 MewSynthVX。**高级覆盖（Advanced Overrides）** 仅用于手动排障，常规目录设置无需修改。

### 支持的资源类型

| 类型 | Windows | Linux | macOS |
| --- | --- | --- | --- |
| R1 STD | 支持 | 支持 | 支持 |
| R2 STD | 支持 | 支持 | 支持 |
| R2 AI | 支持 | 支持 | 支持 |
| R2 AI Flat | 支持 | 支持 | 支持 |
| R3 AI | 支持 | 支持 | 支持 |
| R3 AI 2 | 支持 | 支持 | 支持 |
| Inst（乐器） | 支持 | 支持 | 支持 |

### 配置与资源目录位置

MewSynthVX 首次启动时会尝试从 RynthVX 复制已有偏好设置和资源路径。后续配置独立保存，托管声库和乐器库继续使用原有资源目录。

| 平台 | 配置与默认渲染缓存 | 共享资源目录 |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%/MewSynthVX` | `%LOCALAPPDATA%/RynthV` |
| Linux | `$XDG_CONFIG_HOME/MewSynthVX` | `$XDG_CONFIG_HOME/RynthV` |
| macOS | `~/Library/Application Support/MewSynthVX` | `~/Library/Application Support/RynthV` |

在 Linux 上，若未设置 `XDG_CONFIG_HOME` 或其不是绝对路径，则会回退到 `$HOME/.config`。托管库位于资源目录下的 `Library/Voices`、`Library/Instruments` 与 `Library/Phonemes` 中；用户在设置中额外添加的目录则保持原地读取。

内置音素表使用配置目录下的 `Library/Phonemes/bundled-v1`。此目录由应用管理，自定义音素表请通过设置添加。参见 [第三方声明](THIRD-PARTY-NOTICES.txt) 和 [MIT 许可](LICENSE)。

## 编译与运行

需要 Rust 1.99.0（见 `rust-toolchain.toml`）。

日常开发可用 `cargo run --locked --profile fast`。快速构建保留 release 的优化级别，关闭 LTO，每个 crate 使用 16 个代码生成单元。产物位于 `target/fast/`。Windows 打包脚本可传入 `-Profile fast`，macOS 和 Linux 使用 `bash installers/package.sh fast`。

### GitHub Actions

在 **Build and release MewSynthVX** 中选择 `Run workflow`。手动构建默认使用 `fast`，下载名称以 `fast-` 开头的产物即可查看软件包和 `cargo-timing.html`。首次构建会为该配置建立独立缓存。

- `platform=all` 同时构建 Windows x64 和 macOS arm64。后者优先使用 Apple 芯片，原生任务结束后若无产物则尝试 Intel 交叉编译。原生机器长时间排队时可选 `macos_runner=intel` 直接交叉编译。
- 版本标签触发的发布使用 `release`，启用 Thin LTO 和单个代码生成单元。手动发布时，先在 `master` 上选 `profile=release` 和 `platform=all`，成功后将该次运行编号填入 `source_run` 再运行一次。复用产物时，构建选项不生效。

### Windows

需要 MSVC、Windows SDK 以及支持 DirectX 12 的显卡。

```powershell
cargo run --release
```

内部 Cargo 包名仍为 `rynthvx`。在项目根目录使用 PowerShell 7 构建 Windows 便携 ZIP，产物位于 `dist/`。

```powershell
cargo build --release --locked -p rynthvx --bin rynthvx
if ($LASTEXITCODE) { throw "Build failed" }
./scripts/package_portable.ps1
```

#### VST3 与 ARA2 插件

在 Windows 上编译、打包并安装 `MewSynthVX Plugin.vst3` 与 `MewSynthVX ARA.vst3`：

```powershell
cargo build --release -p rynthv_plugin_vst3 -p rynthv_ara_vst3
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts\package_vst3.ps1 -Profile release
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts\install_vst3.ps1
```

请以管理员身份打开 PowerShell 运行 `install_vst3.ps1`，以将 `target\vst3\` 中的插件包复制到 `C:\Program Files\Common Files\VST3`。

### Linux

支持 X11 与 Wayland，渲染后端可使用 Vulkan 或 OpenGL。Ubuntu 24.04 参考命令如下：

```sh
sudo apt install build-essential pkg-config libasound2-dev libwayland-dev libxkbcommon-dev \
  fontconfig fonts-noto-cjk libvulkan1 libegl1 libgl1 xdg-desktop-portal xdg-desktop-portal-gtk
cargo build --release --locked --bins
./target/release/rynthvx
```

需要可用的显卡驱动、ALSA 音频设备，以及与当前桌面环境匹配的 XDG Portal 后端（KDE 桌面请使用 `xdg-desktop-portal-kde`）。

### macOS

需要安装 Xcode 命令行工具以及支持 Metal 的 Mac。首次构建前请运行：

```sh
xcode-select --install
```

随后在项目根目录构建并运行：

```sh
cargo build --release --locked --bins
./target/release/rynthvx
```

如需查看命令行合成与诊断工具用法，可运行：

```sh
cargo run --release --locked --bin rynthvx-synth -- --help
```
