---
description: "在 Windows、macOS 和 Linux 上安装、启动、升级和卸载 Arcana World。"
---

# 安装与升级

## 安装 {#install}

从 [GitHub 最新版本](https://github.com/TarocchiLive/arcana-world/releases/latest)下载对应系统与架构的压缩包。以 Windows x64 为例：

| 版本 | 文件名 | 包含内容 |
| --- | --- | --- |
| 最小版本 | `arcana-world-minimal-windows-amd64.zip` | 终端主程序，可管理直播、OBS、弹幕和 WebSocket 广播 |
| 完整版本 | `arcana-world-windows-amd64.zip` | 同一主程序提供终端与原生 GUI，另附原生浮层、精美浮层和语音组件 |

Windows 和 Linux 的 ARM64 设备将 `amd64` 替换为 `arm64`。Apple 芯片的 Mac 选择 `darwin-arm64`。压缩包内没有外层文件夹，请先新建文件夹再解压到其中。以下以完整版本为例。

::: code-group

```text [Windows]
1. 新建文件夹，例如 D:\arcana-world。
2. 右键压缩包 →「全部解压缩」，解压到该文件夹。
3. 在该文件夹中右键选择「在终端中打开」，在 PowerShell 中运行：
   .\arcana-world.exe --tui
```

```sh [macOS]
mkdir -p ~/arcana-world
tar -xf ~/Downloads/arcana-world-darwin-arm64.tar.xz -C ~/arcana-world
cd ~/arcana-world
xattr -dr com.apple.quarantine .
./arcana-world --tui
```

```sh [Debian / Ubuntu]
sudo apt-get update
sudo apt-get install -y ca-certificates curl
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://tarocchilive.github.io/apt/tarocchilive-archive-keyring.gpg | sudo tee /etc/apt/keyrings/tarocchilive.gpg >/dev/null
sudo chmod 0644 /etc/apt/keyrings/tarocchilive.gpg
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/tarocchilive.gpg] https://tarocchilive.github.io/apt stable main" | sudo tee /etc/apt/sources.list.d/tarocchilive.list
sudo apt-get update
sudo apt-get install arcana-world
arcana-world --tui
```

```sh [其他 Linux]
mkdir -p ~/arcana-world
tar -xf ~/Downloads/arcana-world-linux-amd64.tar.xz -C ~/arcana-world
cd ~/arcana-world
./arcana-world --tui
```

:::

Windows 10 用户使用终端界面前，请先阅读[终端入门](/guide/terminal)，否则可能出现乱码。

::: details 用 Scoop 或 Nix 安装
Windows 上使用 Scoop：

```powershell
scoop bucket add tarocchilive https://github.com/TarocchiLive/scoop-bucket
scoop install tarocchilive/arcana-world
```

NixOS 或已安装 Nix 的 Linux / macOS 可从源码构建：

```sh
git clone https://github.com/TarocchiLive/arcana-world.git
cd arcana-world
nix build
./result/bin/arcana-world --tui
```

使用 `nix build .#arcana-world` 可改为构建最小版本。Nix 构建的程序位于只读的 `/nix/store` 中，无法安装本地语音模型，完整版本仍可使用云端语音。
:::

### macOS：放行下载的程序 {#macos-quarantine}

macOS 会为浏览器下载的程序添加隔离标记并阻止其运行。上文的 `xattr -dr com.apple.quarantine .` 会在解压后的文件夹中放行整套程序，包括浮层和语音辅助程序。仅在「系统设置」中允许主程序不够，语音播报可能没有声音。

每次升级替换文件后，都需要在新文件夹中重新运行该命令。

## 首次启动 {#first-launch}

首次启动默认打开终端界面的「直播」页。按[快速上手：终端界面](/guide/start-tui)完成扫码登录、连接 OBS 和第一次开播。

完整版本可在退出当前界面后，运行 `./arcana-world --gui`（Windows PowerShell：`.\arcana-world.exe --gui`）打开原生窗口。如何保存默认界面见[命令行参数](/reference/cli#launch)。

## 升级 {#update}

原生窗口在「设置 → 更新」中点「立即检查」。发现新版后，可从顶栏或设置页打开 GitHub 发布页。复查失败时会显示原因，保留本次运行中已确认的发布入口。确认无需更新后，入口消失。

终端界面启动时自动检查更新，有新版本时标题旁显示「↑ 新版本」标签。按 `8` 打开「设置」，在「更新」中可关闭「启动时检查更新」或手动「检查更新」。手动检查的结果和失败原因可在「日志」页查看。

::: code-group

```text [压缩包]
1. 退出 Arcana World。
2. 下载新版压缩包并完整解压到新文件夹，不要混用不同版本的主程序和辅助程序。
3. macOS 需在文件夹中重新运行：
   xattr -dr com.apple.quarantine .
```

```sh [APT]
sudo apt-get update
sudo apt-get install --only-upgrade arcana-world
```

```powershell [Scoop]
scoop update arcana-world
```

```sh [Nix]
cd arcana-world
git pull
nix build
```

:::

设置、账号和弹幕历史保存在数据目录中，升级不会影响这些数据。如果解压到了新文件夹，可将原文件夹中已安装的 `models/tts/` 移到新目录，以保留本地语音模型。

## 卸载 {#uninstall}

压缩包版直接删除整个程序文件夹；APT 使用 `sudo apt-get remove arcana-world`，Scoop 使用 `scoop uninstall arcana-world`。

卸载不会删除设置和账号，重新安装后仍可使用。如需同时清除数据，请先在程序的「设置」中清除应用数据再卸载，详见[数据目录与重置](/reference/data)。
