---
description: "在 Windows、macOS 和 Linux 上安装、首次启动、升级和卸载 Arcana World。"
---

# 安装与升级

下载对应系统的压缩包，解压后就能运行。

## 安装 {#install}

从 [GitHub Releases](https://github.com/TarocchiLive/arcana-world/releases/latest) 下载：

| 系统 | 文件名 |
| --- | --- |
| Windows x64 | `arcana-world-windows-amd64.zip` |
| Windows ARM64 | `arcana-world-windows-arm64.zip` |
| macOS（Apple 芯片） | `arcana-world-darwin-arm64.tar.xz` |
| Linux x64 | `arcana-world-linux-amd64.tar.xz` |
| Linux ARM64 | `arcana-world-linux-arm64.tar.xz` |

解压到单独的文件夹，保留主程序旁的 `libexec` 文件夹。图形界面、浮层和语音都在里面。

::: code-group

```text [Windows]
1. 新建文件夹，例如 D:\arcana-world。
2. 右键压缩包 →「全部解压缩」，解压到该文件夹。
3. 双击 arcana-world-gui.exe 打开图形界面。
```

```sh [macOS]
mkdir -p ~/arcana-world
tar -xf ~/Downloads/arcana-world-darwin-arm64.tar.xz -C ~/arcana-world
cd ~/arcana-world
xattr -dr com.apple.quarantine .
./arcana-world --gui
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
arcana-world --gui
```

```sh [其他 Linux]
# ARM64 请换成对应的文件名
mkdir -p ~/arcana-world
tar -xf ~/Downloads/arcana-world-linux-amd64.tar.xz -C ~/arcana-world
cd ~/arcana-world
./arcana-world --gui
```

:::

::: details 用 Scoop 或 Nix 安装
Windows 上使用 Scoop：

```powershell
scoop bucket add tarocchilive https://github.com/TarocchiLive/scoop-bucket
scoop install tarocchilive/arcana-world
arcana-world --gui
```

NixOS 或已安装 Nix 的 Linux / macOS 可从源码构建：

```sh
git clone https://github.com/TarocchiLive/arcana-world.git
cd arcana-world
nix build
./result/bin/arcana-world --gui
```

Nix 安装目录只读，无法安装本地语音模型，语音播报请选用在线语音。
:::

### macOS：放行下载的程序 {#macos-quarantine}

macOS 会拦截从网上下载的程序。确认下载来源可信后，在解压目录中运行：

```sh
xattr -dr com.apple.quarantine .
```

这条命令同时放行主程序、浮层和语音组件。

## 首次启动 {#first-launch}

Windows 上双击 `arcana-world-gui.exe` 始终打开图形界面，可以右键为它创建桌面快捷方式。

直接运行主程序 `arcana-world`，首次会进入[终端界面](/guide/terminal)。想让它以后也打开图形界面，先退出程序，再运行一次：

::: code-group

```powershell [Windows]
.\arcana-world.exe --default-gui
```

```sh [macOS / Linux]
./arcana-world --default-gui
```

```sh [APT / Scoop]
arcana-world --default-gui
```

:::

命令保存选择后退出，之后不带参数启动主程序会打开图形界面。改回终端界面用 `--default-tui`。两个界面共用账号和设置。

接下来：[第一次开播](/guide/start)。

## 升级 {#update}

在「设置 → 更新」中点「立即检查」查看是否有新版本。升级前完全退出程序，再按原来的安装方式更新：

::: code-group

```text [压缩包]
1. 下载新版压缩包，完整解压到新文件夹。
2. 不要只替换主程序：主程序和 libexec 必须是同一版本。
3. macOS 需在新文件夹中重新运行：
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

设置、账号和弹幕历史保存在[数据目录](/reference/data)中，升级后仍在。本地语音模型在程序旁的 `models/tts/`，换了文件夹时一并复制过去。旧版 ONNX 模型不能继续使用，需要[重新安装](/features/tts#install-models)。

## 卸载 {#uninstall}

- 压缩包：退出程序后删除整个文件夹。
- APT：`sudo apt-get remove arcana-world`
- Scoop：`scoop uninstall arcana-world`

卸载不会删除账号和设置。想一并清除，先在程序中[清除应用数据](/reference/data#reset)，再卸载。
