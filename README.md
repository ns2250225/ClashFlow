<div align="center">
  <img src="assets/app_icon.png" alt="ClashFlow Logo" width="112" height="112" />
  <h1>ClashFlow</h1>
  <p><strong>可爱新野兽风（Cute Neo-Brutalism）Windows 桌面代理客户端</strong></p>
  <p>全栈纯 Rust 驱动：基于 <strong>Rust + GPUI 0.3 + <a href="https://github.com/meow-rs/meow-rs">meow-rs</a> 代理内核 + TUN 免提权增强服务插件</strong> 构建</p>
</div>

---

<div align="center">
  <img src="ui/screen.png" alt="ClashFlow 界面预览" width="900" />
</div>

## ✨ 核心特性

### 🎨 原生 GPU 加速界面（Cute Neo-Brutalism）
- **100% 原生 Rust + GPUI 0.3 渲染**：无 Electron / WebView 内存负担，支持高 DPI 缩放、中文输入法（IME）、紧致居中窗口布局与多尺寸矢量应用图标。
- **顶部一体化悬浮胶囊栏**：集成品牌状态、核心版本（`meow v0.34.x`）、页面导航（**代理 / 日志 / 统计 / 设置**）、路由模式切换（**规则分流 / 全局代理 / 直接连接**）、定宽防抖动实时上下行速率以及 `:7890` 一键复制终端代理命令。
- **关闭自动最小化到托盘**：点击窗口关闭按钮自动隐藏至 Windows 右下角工具栏系统托盘并保持后台代理运行，左键/双击恢复窗口，右键菜单快捷切换页面、系统代理或彻底退出。

### 🚀 meow-rs 纯 Rust 代理内核与节点管理
- **高性能低占用 Rust 内核**：采用 [meow-rs](https://github.com/meow-rs/meow-rs)（Clash / Mihomo 协议与 API 兼容的独立 Rust 实现），毫秒级启动、极低待机内存占用（~16 MB），支持 Shadowsocks、Trojan、VLESS、VMess、Hysteria2、TUIC、AnyTLS、WireGuard、MASQUE、TrustTunnel、Snell、HTTP、SOCKS5 等主流协议与 `dialer-proxy` 链式代理。
- **全策略组手动选点**：支持在 `Selector`、`URLTest`（如自动选择、优选 IPv4）、`Fallback`（故障转移）及 `GLOBAL` 策略组中直接点击选择并固定对应节点；针对自动策略组提供一键「恢复自动」按钮。
- **每 3 秒后台静默自动测速**：后台定时无闪烁刷新当前线路与策略组延迟（内置防重叠锁），支持单节点点测、一键全组测速、按延迟排序与关键词实时搜索，可在设置中自由开关。
- **完整订阅管理**：支持远程订阅 URL（自动解析 `Subscription-Userinfo` 流量与剩余天数）与本地 YAML 文件导入、单订阅更新/重载、全部更新以及带二次防误触确认的任意订阅删除。
- **系统代理与端口冲突避让**：原生 Windows 注册表 + WinInet 实时接管系统代理，控制端口自动探测避让占用，退出时仅恢复本应用开启的代理设置。

### 🛡️ TUN 增强插件（安装一次，永久免管理员权限启停 TUN）
- 独立 Windows 系统服务组件 **`clashflow-service.exe`**（服务名 `ClashFlowService`，协议版本 `0.3.0-meow`），以 `LocalSystem` 后台运行。
- 通过带安全描述符（SDDL ACL）的命名管道 `\\.\pipe\clashflow-service` 与普通用户桌面端通信，服务端仅执行安装阶段受管理员权限保护部署在 `%ProgramData%\ClashFlow\service\` 下的受信任 `meow.exe`、`wintun.dll` 与运行库 DLL，并自动检测旧版服务提示一键升级。
- 仅首次安装或卸载服务时需一次 UAC 授权，此后桌面端以普通用户权限即可随时秒级开关 TUN 虚拟网卡；退出或停止内核前会自动优雅关闭 TUN 并兜底恢复残留的 `127.0.0.1` 系统网卡 DNS，杜绝关闭后直连软件断网。

### 📊 日志监控、流量统计与高级设置
- **日志页面**：
  - 实时接入 meow-rs `/connections` 与 `/logs` WebSocket 流，同屏或分标签查看经过软件的活跃/历史连接（主机、端口、来源进程、命中规则、代理链路、上下行流量及单条/全部断开）与内核运行日志（按 `INFO / WARN / ERROR / DEBUG` 过滤、搜索、暂停与清空）。
- **统计页面**：
  - 持久化记录并展示**今日、本月、最近 30 天、本次会话**以及**每个订阅**的流量使用统计，内置原生 GPUI 绘制的 30 天堆叠柱状趋势图（点击任意日期查看明细）。
- **设置页面**：
  - **实时内存监控**：每 2 秒自动采集 ClashFlow 客户端、meow-rs 代理内核与 TUN 增强服务的 PID 与实时内存占用。
  - **网络与端口设置**：自定义混合代理端口（`mixed-port`）、允许局域网连接（`allow-lan`）、TUN 协议栈（`lwip / mixed / system`）与每 3 秒自动测速开关。
  - **独立 DNS 覆写设置（类似 Clash Verge Rev）**：独立配置 `default-nameserver`、`nameserver`、`fallback`（默认纯 IP DoH `1.1.1.1` / `8.8.8.8` 并开启 `respect-rules` 走代理防污染）、`proxy-server-nameserver`、`enhanced-mode`（`fake-ip / redir-host`）、`fake-ip-range`、`fake-ip-filter`、`IPv6`、`listen` 及一键预设方案；内置 **「测试 DNS」** 一键并发校验国内外解析与上游来源，以及残留 `127.0.0.1` 网卡 DNS 自动检测与 **「一键恢复系统 DNS」** 功能。优先级严格高于订阅自带 DNS，更新或切换订阅均不受影响。
  - **自定义分流规则（支持导入/导出）**：支持 `DOMAIN-SUFFIX`、`DOMAIN`、`DOMAIN-KEYWORD`、`IP-CIDR`、`PROCESS-NAME` 规则的增删改启停，自动置顶高优先级写入配置并热重载生效；支持通过原生 Windows 文件对话框导入/导出 `.yaml / .json / .txt`，以及一键剪贴板导入与自动去重。
  - **开机自动启动**：直接配置 Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 开机静默启动至托盘。

### 📦 单文件无黑框绿色发布（零运行库依赖）
- 主程序与 TUN 服务组件采用 **静态 CRT（`+crt-static`）** 编译，同时 Release 单文件内置 Gzip 压缩的 `meow.exe`、`wintun.dll`、无黑框 `clashflow-service.exe` 及 `meow.exe` 所需的 `msvcp140.dll` / `vcruntime140.dll` / `vcruntime140_1.dll`，生成单一独立的 **`dist/ClashFlow.exe`**（`IMAGE_SUBSYSTEM_WINDOWS_GUI`，约 31 MB，全程无控制台黑框）。
- **无需预装 Visual C++ Redistributable**：拷贝到任意纯净 Windows 10 / 11 电脑即可双击直接运行。
- 首次启动会自动将旧版 `%APPDATA%\MihomoFlow` 中的订阅、自定义规则、DNS 覆写与流量统计数据平滑迁移至 `%APPDATA%\ClashFlow`。

---

## 🏗️ 项目结构

```text
├── Cargo.toml                         # Rust Workspace 配置
├── assets/
│   ├── app_icon.png                   # 512x512 应用图标预览
│   └── app_icon.ico                   # 多尺寸 Windows 应用图标 (16~256px)
├── ui/
│   ├── screen.png                     # 原始 UI 设计稿参考
│   └── code.html                      # 原始 HTML/Tailwind 设计原型
├── scripts/
│   ├── download-core.ps1              # 下载/更新 meow-rs 内核与 Wintun 驱动
│   ├── generate-icon.ps1              # 生成多尺寸 Neo-Brutalist 应用图标
│   └── build-release.ps1              # 一键构建单一无黑框独立 ClashFlow.exe
└── crates/
    ├── clashflow-common/              # 共享数据模型、路径查找、旧版数据迁移与命名管道 IPC 协议
    ├── clashflow-service/             # TUN 免提权 Windows 服务插件 (clashflow-service.exe)
    ├── clashflow-core/                # meow-rs 内核托管、REST/WS API、订阅、DNS 覆写、流量统计、规则导入导出、系统代理、开机启动、内存监控
    └── clashflow-app/                 # GPUI 桌面界面、系统托盘、原生文件框与内置资源自解压
```

---

## 🛠️ 环境准备与构建运行

### 环境要求
- Windows 10 / 11 (x86_64)
- Rust 工具链（`rustc` / `cargo`，支持 Rust 2024 edition）
- Visual Studio Build Tools（MSVC C++ 工具集与 Windows SDK）

### 1. 下载 meow-rs 内核与 Wintun 驱动

```powershell
.\scripts\download-core.ps1
```

该脚本会自动从 [meow-rs Releases](https://github.com/meow-rs/meow-rs/releases) 下载 `meow-windows` 与配套 `wintun.dll` 至 `resources/` 目录。

### 2. 开发模式编译与运行

```powershell
# 编译工作区全部组件
cargo build --workspace

# 运行单元测试
cargo test --workspace

# 启动桌面客户端（普通用户权限即可）
.\target\debug\clashflow.exe
```

### 3. 一键构建单一独立无黑框发布版

```powershell
.\scripts\build-release.ps1
```

构建完成后将在 `dist/` 目录下生成唯一文件 **`dist\ClashFlow.exe`**，静态链接 CRT 并内嵌图标、meow-rs 内核、Wintun 驱动、TUN 服务插件及配套 VC++ 运行库 DLL，可独立分发至未安装 VC++ 运行库的纯净 Windows 电脑双击运行。

---

## 🔌 TUN 免提权服务插件说明

1. 启动 ClashFlow 后，点击黄色「TUN 虚拟网卡」卡片或其「安装插件」按钮。
2. 在弹窗中点击「一键安装并开启 TUN」，同意一次 Windows UAC 提权授权。
3. 安装程序会自动注册并启动 `ClashFlowService` 系统服务（如检测到旧版 `MihomoFlowService` 或旧版 Mihomo 内核服务也会自动清理并升级替换）；此后每次以普通权限运行客户端均可直接开关 TUN 虚拟网卡，无需再次提权。
4. 如需卸载，可在客户端 TUN 插件管理弹窗中点击「卸载插件」，或在管理员终端执行：
   ```powershell
   clashflow-service.exe uninstall
   ```

---

## 🧩 技术栈

- **语言与异步运行时**：Rust 2024 + Tokio
- **桌面 UI 框架**：[GPUI 0.3](https://gpui.rs) (`gpui` + `gpui_platform`)
- **代理内核与虚拟网卡**：[meow-rs](https://github.com/meow-rs/meow-rs) (Rust Clash/Mihomo 兼容内核) + [Wintun](https://www.wintun.net/)
- **网络与序列化**：`reqwest` (SChannel native-tls)、`tokio-tungstenite`、`serde` / `serde_json` / `serde_yaml_ng`
- **Windows 原生集成**：`windows-sys`、`windows-service`（系统服务、命名管道、WinInet 系统代理、系统托盘、注册表开机启动、进程内存查询、原生文件对话框）

## 📄 开源协议

本项目基于 [MIT License](LICENSE) 开源。
