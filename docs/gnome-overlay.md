# GNOME 精美浮层

GNOME Wayland 不提供 layer-shell 协议，精美浮层需要配套的 GNOME Shell 扩展才能固定位置并保持在其他窗口之上。扩展只管理窗口的位置和层级，画面和动效与其他桌面一致。

原生浮层不支持 GNOME Wayland。精美浮层在 X11 会话中无需扩展；在 GNOME Wayland 会话中，扩展不可用时不会自动改用 XWayland。

返回 [Arcana World Overlay](../cmd/arcana-world-overlay/README.md)。

## 适用版本

扩展声明支持 GNOME Shell 45 至 51。请使用 Wayland 会话，并在登录桌面的同一用户下安装和启用扩展。

## 安装

扩展位于 Linux 完整发行包和源码仓库的 `extensions/gnome/arcana-overlay@arcana-world`。在解压目录或项目根目录执行：

```sh
dest="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/arcana-overlay@arcana-world"
mkdir -p "$dest"
src=extensions/gnome/arcana-overlay@arcana-world
cp "$src/metadata.json" "$src/extension.js" "$dest/"
```

注销并重新登录 GNOME，然后启用扩展：

```sh
gnome-extensions enable arcana-overlay@arcana-world
```

在原生窗口「浮层 → 位置与尺寸」或终端「弹幕浮层」页选择「精美浮层」，打开浮层开关。可用「示例预览」检查位置，不需要等待直播间消息。

## 使用说明

- 浮层最终位置由 GNOME 决定，与顶栏重叠时可能被移到顶栏下方。
- 同一时间只能运行一个精美浮层。
- 锁屏或禁用扩展会关闭浮层。解锁或重新启用扩展后，关闭再打开「浮层」开关。

## 更新与卸载

更新 Arcana World 后，重新执行安装中的复制命令，再注销并重新登录。

卸载扩展：

```sh
gnome-extensions uninstall arcana-overlay@arcana-world
```

## 常见问题

在原生窗口「操作记录」或终端「日志」查看操作结果。若只看到简短提示，在数据目录的 `logs/arcana-world.log` 查找具体原因。

| 错误信息包含 | 处理 |
| --- | --- |
| `GNOME requires a connected session D-Bus` | 从已登录的图形桌面启动应用，检查当前用户的会话总线 |
| `enable the Arcana Elegant GNOME Shell extension` | 扩展没有运行。确认已安装并重新登录，再执行启用命令 |
| `An overlay owner is already active` | 已有一个精美浮层在运行，先关闭它 |
| `extension disabled or service owner changed`、`extension disconnected` | 锁屏或扩展被禁用。恢复后关闭再打开「浮层」开关 |
| `initial placement timed out`、`Window placement timed out` | 浮层窗口 5 秒内没有显示。关闭再打开「浮层」开关重试 |

## 从源码构建

用 `make overlay-gpui` 构建精美浮层，依赖见[从源码构建](building.md#精美浮层)。扩展是 JavaScript 源码，无需编译。
