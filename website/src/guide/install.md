---
description: "在 Windows、macOS 和 Linux 上安装、启动、升级和卸载 Arcana World。"
---

# 安装与升级

## 安装 {#install}

从 [GitHub Releases](https://github.com/TarocchiLive/arcana-world/releases/latest) 下载对应的压缩包，解压到单独的文件夹，保留主程序旁的 `libexec` 文件夹（图形界面、浮层和语音组件）。

| 系统 | 文件名 |
| --- | --- |
| Windows x64 | `arcana-world-windows-amd64.zip` |
| Windows ARM64 | `arcana-world-windows-arm64.zip` |
| macOS（Apple 芯片） | `arcana-world-darwin-arm64.tar.xz` |
| Linux x64 | `arcana-world-linux-amd64.tar.xz` |
| Linux ARM64 | `arcana-world-linux-arm64.tar.xz` |

Linux 解压示例使用 x64 文件名。Debian / Ubuntu 也可直接通过 APT 安装。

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

Windows 10 出现乱码时，改用 [Windows Terminal](/guide/terminal#win10)。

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

Nix 安装目录只读，语音播报请选用在线音色。
:::

### macOS：放行下载的程序 {#macos-quarantine}

确认下载来源可信后，在解压目录中运行 `xattr -dr com.apple.quarantine .`，同时放行主程序、浮层和语音组件。

## 首次启动 {#first-launch}

- **[原生窗口](/guide/start-gui)**：将安装示例中的 `--tui` 换成 `--gui`。Windows PowerShell 使用 `.\arcana-world.exe --gui`。想让下次启动直接打开窗口，用 `--default-gui` [保存默认界面](/reference/cli#launch)。
- **[终端界面](/guide/start-tui)**：首次不带参数启动时默认打开「直播」页，按 `5` 进入「账号」扫码登录。

切换前先退出已有实例。处于[轻量模式](/guide/start-gui#lite)时，可从系统托盘恢复主窗口。

## 升级 {#update}

在「设置 → 更新」中手动检查更新，或开启「启动时检查更新」。终端按 `8` 打开设置。升级前完全退出应用，按原安装方式更新。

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

设置、账号和弹幕历史保存在数据目录中，升级不会影响这些数据。如果解压到了新文件夹，可将程序旁的 `models/tts/` 一并迁移。旧版 ONNX 语音模型不能直接使用，请[重新安装本地模型](/features/tts#install-models)。

## 卸载 {#uninstall}

压缩包版直接删除整个程序文件夹；APT 使用 `sudo apt-get remove arcana-world`，Scoop 使用 `scoop uninstall arcana-world`。

卸载不会删除设置和账号，重新安装后仍可使用。如需同时清除数据，请先在程序的「设置」中清除应用数据再卸载，详见[数据目录与重置](/reference/data)。
