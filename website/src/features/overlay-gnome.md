---
description: "在 GNOME Wayland 上安装配套扩展，使用精美浮层。"
---

# GNOME 上的浮层

安装配套的 GNOME Shell 扩展后，精美浮层可以固定位置并保持在最上方。

适用于 GNOME 45 至 51 的 Wayland 会话。其他桌面不需要这个扩展。

## 安装 {#install}

1. 在 Linux 发行包的解压目录中运行：

   ```sh
   dest="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/arcana-overlay@arcana-world"
   mkdir -p "$dest"
   cp extensions/gnome/arcana-overlay@arcana-world/{metadata.json,extension.js} "$dest/"
   ```

2. 注销并重新登录。
3. 启用扩展：

   ```sh
   gnome-extensions enable arcana-overlay@arcana-world
   ```

4. 在 Arcana World 中选择「精美浮层」并[开启浮层](/features/overlay#enable)。

## 升级和卸载 {#update}

升级 Arcana World 后，重新执行安装的第 1、2 步。

卸载：`gnome-extensions uninstall arcana-overlay@arcana-world`

## 出现错误 {#errors}

锁屏会关闭浮层，解锁后关闭再打开浮层开关即可。其他错误按提示内容处理：

| 错误信息包含 | 处理 |
| --- | --- |
| `enable the Arcana Elegant GNOME Shell extension` | 扩展没有运行。确认已安装并重新登录，再运行启用命令 |
| `An overlay owner is already active` | 已有一个精美浮层在运行，先关闭它 |
| `extension disabled or service owner changed`、`extension disconnected` | 锁过屏，或扩展被停用。恢复后关闭再打开浮层 |
| `initial placement timed out`、`Window placement timed out` | 浮层没能及时显示，关闭再打开浮层 |
