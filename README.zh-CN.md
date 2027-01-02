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
| Windows x64 便携版 | `MewSynthVX-windows-x86_64-portable.zip` | 完整解压后启动 `MewSynthVX.exe`。含独立编辑器和 CLI，不注册文件关联 |
| Windows x64 安装版 | `MewSynthVX-windows-x86_64.exe` | 可选编辑器和插件。安装编辑器时注册 `.rvp` 打开方式，保留已有默认应用。插件安装到 `%CommonProgramFiles%\VST3` |
| macOS（Apple 芯片） | `MewSynthVX-macos-arm64.pkg` | 在“自定”中选择组件。插件位于 `~/Library/Audio/Plug-Ins/VST3` |

Linux x64 和 Intel Mac 安装包仍可从 [v1.5.0-mew](https://github.com/Morpheus799/MewSynthVX/releases/tag/v1.5.0-mew) 下载。后续版本请按下方的 [Linux](#linux) 或 [macOS](#macos) 说明自行编译。Linux 插件需要支持 X11 的宿主。

Windows 和 macOS 安装包没有开发者签名。独立编辑器每 24 小时检查一次更新，也可使用 **帮助 → 检查更新**。检查和下载会读取代理环境变量以及 Windows、macOS 的系统代理设置。下载可暂停，网络中断或关闭编辑器后，再次检查更新即可继续。若服务器不支持续传，会从头下载。

更新包缓存在用户配置目录的 `updates` 子目录中。每次复用前都会核对文件大小和 SHA-256。安装版会在安装后重启。便携版和插件可点击「在文件夹中显示」，关闭编辑器或宿主后再解压 ZIP 或运行安装包。

MewSynthVX 插件使用独立的类标识。已有 DAW 工程如果使用 RynthVX 插件，请保留原插件。要迁移到 MewSynthVX，可先用原插件导出工程，再用新插件打开。

## 多工程

独立版在同一个窗口内使用工程标签页。可以多选打开文件、拖入多个工程，或从资源管理器再次打开。重复打开同一个文件会定位到已有标签。VST3 和 ARA 仍由宿主分别管理工程。

- 拖动标签调整顺序，点击加号或双击空白处新建。中键或 `Ctrl+W` 关闭，`Ctrl+Tab` 和 `Ctrl+Shift+Tab` 前后切换。macOS 使用 ⌘。
- 每个工程独立保存撤销历史、选区、视图、播放位置和恢复快照。切换时暂停原工程。圆点标记未保存的修改，退出时逐个确认。
- 前台工程独占播放和 MIDI 设备。最近访问的一个后台工程保留合成状态，闲置后释放。后台编辑和音频请求会按需恢复合成，已加载的兼容声库可复用。

正常退出后，独立版会在下次启动时恢复窗口位置、大小、最大化状态、已保存的工程标签顺序、活动工程和各自的编辑视图。播放头会回到上次的位置，播放保持暂停。启动时指定文件会优先显示该文件。找不到的文件会跳过。用户配置目录中的 `desktop-session.json` 只记录路径和界面状态。未命名工程仍需在退出前保存，放弃的修改不会恢复。

## 连接外部 Agent

独立版最小化后仍会处理查询、预览、自动编辑和已授权的片段音频请求。需要审批的编辑会返回 `APPROVAL_REQUIRES_WINDOW`，请恢复窗口并重新确认工程状态后再发起请求。每次重新打开工程都会分配新的工程 ID。

CLI 和 MCP 将桥接请求的开始时间、耗时、请求 ID、操作名和结果码写入用户配置目录中的 `agent-bridge/requests.jsonl`，文件达到 2 MiB 后重新记录。日志不含请求参数、脚本、工程路径或凭据。`BRIDGE_TIMEOUT` 表示等待响应超时，`SESSION_CHANGED` 表示会话已更换，`BRIDGE_CLOSED` 表示等待期间桥接已关闭。

1. 打开 **设置 → 实验功能 → 自动化**，勾选 **启用本地助手桥接**。桥接默认关闭，同一配置目录只允许一个窗口持有桥接。
2. 选择 **只读**（仅查询）、**审批**（每次修改前确认，默认）或 **自动**（允许本机已连接的助手直接执行可撤销编辑）。切换权限会更换会话，取消待审批的请求。
3. 选择 **MCP 配置**，点击 **复制配置**，将 JSON 合并到支持 `mcpServers` 的客户端配置中。也可以手动指定编辑器旁的 CLI 为可执行文件，唯一参数为 `mcp`。服务使用标准输入输出，无需开放端口。
4. 关闭设置后先调用 `ping` 和 `list_projects`。多个工程同时打开时，用 `select_project` 绑定目标，或在工具参数里指定 `projectId`。CLI 使用 `project list`，再用 `--project ID project status`。切换标签不会改变 Agent 的目标。工程关闭后原 ID 失效，重新打开也需要重新选择。确认目标后读取 `get_project` 和 `get_editor_context`。写入前要重新检查目标内容和版本。用 `preview_script` 预览脚本后，调用 `run_script` 时传入 `expectedRevision` 和预览返回的 `previewToken`，也可以用原脚本 `code` 代替令牌。不使用 MCP 时可复制 **接入说明**，或为自定义客户端复制 **桥接 JSON**。

编曲区和钢琴卷帘的标尺、横向滚动条会标出 Agent 涉及的段落。蓝色表示预览，紫色表示编辑中，橙色表示等待审批，绿色表示刚刚应用。状态栏显示轨道和小节号。标记不会移动选区、播放头或视图。审批卡片可拖动，审阅期间可以继续操作编辑器。手动修改工程后，过期的写入会被拒绝。

独立编辑器附带 `MewSynthVX.Cli.exe`，macOS 版位于应用包的 `Contents/MacOS/mewsynthvx-cli`。复制接入说明时会自动提供本机 CLI 路径。外部 Agent 可以从空白工程添加人声轨、设置速度拍号、选择已安装的歌手、编辑歌词与音素、批量调节音高和声线曲线，也能导入单声部 MIDI，查询合成后的音高和音素时间。

```powershell
.\MewSynthVX.Cli.exe ping
.\MewSynthVX.Cli.exe docs script-api
.\MewSynthVX.Cli.exe script run --code 'print(mew.tracks())' --dry-run
```

只读模式也可以在副本上预览。应用脚本时可用 `--revision` 指定预览返回的工程版本。审批框展示实际变更摘要，按 Esc 或拒绝会取消整批修改。每次应用可一次撤销。播放、保存和导出仍由你控制。详见[脚本接口与限制](docs/agent-script-api.md)。

**片段音频** 默认关闭。打开 **设置 → 实验功能 → 自动化 → 允许助手访问音频片段** 后，`render_audio_range` 可以按小节或秒读取人声、干声、乐器或混音。返回临时 WAV 文件路径，或通过 `delivery: "audio"` 直接返回 MCP 音频。不设时长上限，整首歌曲建议用文件方式返回，避免超过客户端的消息大小限制。音频权限独立于编辑权限，开启后只读客户端也可以获取音频，无需逐次审批。混音可能包含录音与伴奏，仅向可信客户端开放。

**局部调音和试听**。用 `get_curve` 读取指定小节的控制点，通过 `g.replaceCurveRange` 替换局部曲线。开启音频权限后，可把预览令牌或脚本交给 `preview_render_audio_range`，在副本上试听单轨人声或干声。试听保留当前工程和撤销历史。`get_synthesis_status` 可查询指定区间是否就绪，`waitMs` 最多等待合成 30 秒。应用预览时令牌仅能使用一次，审批被拒后需要重新预览。

桥接 JSON 供本地文件协议 v3 客户端发现服务使用。请勿把包含会话凭据的 `host.json` 原文粘贴给助手。复制出的配置不含这些凭据。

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

### 版本与发布

[根目录 Cargo.toml](Cargo.toml) 统一管理版本号和版本名。

- **版本号** `workspace.package.version` 使用 Cargo 的三段式版本，例如 `1.7.0`。编辑器、插件和安装包共用该版本号。
- **版本名** `workspace.metadata.mewsynthvx.version-name` 以版本号开头，例如 `1.7.0-mew`。关于页、CLI、MCP 和 GitHub Release 显示完整名称。

更新器通过完整标签 `v<版本名>` 识别发行版，跳过版本号更低的发行版。修改版本号后同步根目录的 `Cargo.lock`。发布说明可写入 `installers/notes/<标签>.md`。

自定义资源环境变量使用 `MEWSYNTHVX_` 前缀，仍兼容旧前缀。

### GitHub Actions

在 **Build and release MewSynthVX** 中选择 `Run workflow`。手动构建默认使用 `fast`，下载名称以 `fast-` 开头的产物即可查看软件包和 `cargo-timing.html`。首次构建会为该配置建立独立缓存。

- `platform=all` 同时构建 Windows x64 和 macOS arm64。后者优先使用 Apple 芯片，原生任务结束后若无产物则尝试 Intel 交叉编译。原生机器长时间排队时可选 `macos_runner=intel` 直接交叉编译。
- 版本标签触发的发布使用 `release`，启用 Thin LTO 与并行代码生成单元（仅 `librnni` 保持单单元），并将 `cargo-timing.html` 上传为独立的 `timings-release-*` 产物。手动发布时，先在 `master` 上选 `profile=release` 和 `platform=all`，成功后将该次运行编号填入 `source_run` 再运行一次。复用产物时，构建选项不生效。

### Windows

需要 MSVC、Windows SDK 以及支持 DirectX 12 的显卡。

```powershell
cargo run --release
```

Cargo 包名为 `mewsynthvx`。在项目根目录使用 PowerShell 7 构建 Windows 便携 ZIP，产物位于 `dist/`。

```powershell
cargo build --release --locked -p mewsynthvx --bin mewsynthvx --bin mewsynthvx-cli
if ($LASTEXITCODE) { throw "Build failed" }
./scripts/package_portable.ps1
```

#### VST3 与 ARA2 插件

在 Windows 上编译、打包并安装 `MewSynthVX Plugin.vst3` 与 `MewSynthVX ARA.vst3`：

```powershell
cargo build --release -p mewsynthvx_plugin_vst3 -p mewsynthvx_ara_vst3
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts\package_vst3.ps1 -Profile release
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts\install_vst3.ps1
```

请以管理员身份打开 PowerShell 运行 `install_vst3.ps1`，以将 `target\vst3\` 中的插件包复制到 `C:\Program Files\Common Files\VST3`。

### Linux

支持 X11 与 Wayland，渲染后端可使用 Vulkan 或 OpenGL。Ubuntu 24.04 参考命令如下：

```sh
sudo apt install build-essential pkg-config libssl-dev libasound2-dev libwayland-dev libxkbcommon-dev \
  fontconfig fonts-noto-cjk libvulkan1 libegl1 libgl1 xdg-desktop-portal xdg-desktop-portal-gtk
cargo build --release --locked --bins
./target/release/mewsynthvx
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
./target/release/mewsynthvx
```

如需查看命令行合成与诊断工具用法，可运行：

```sh
cargo run --release --locked --bin mewsynthvx-synth -- --help
```
