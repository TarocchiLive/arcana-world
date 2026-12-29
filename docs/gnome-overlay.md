# GNOME 精美浮层

GNOME Wayland 下请选择[精美浮层](../cmd/arcana-world-overlay/README.md#开启浮层)，安装配套扩展来固定窗口位置并置顶。X11 会话无需扩展。

## 适用版本

GNOME Shell 45–51。请用登录桌面的账号安装和启用扩展。

## 安装

在 Linux 发行包解压目录或项目根目录执行：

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

## 使用说明

在终端「弹幕浮层」或原生窗口「浮层 → 位置与尺寸」选择「精美浮层」，开启后用「示例预览」检查位置。GNOME 可能将重叠的窗口移到顶栏下方。

## 更新与卸载

更新 Arcana World 后，重新执行安装中的复制命令，再注销并重新登录。

卸载扩展：

```sh
gnome-extensions uninstall arcana-overlay@arcana-world
```

## 常见问题

查看终端「日志」或原生窗口「操作记录」，详情见数据目录的 `logs/arcana-world.log`。

| 错误信息包含 | 处理 |
| --- | --- |
| `GNOME requires a connected session D-Bus` | 从已登录的图形桌面启动应用，检查当前用户的会话总线 |
| `enable the Arcana Elegant GNOME Shell extension` | 扩展没有运行。确认已安装并重新登录，再执行启用命令 |
| `An overlay owner is already active` | 已有一个精美浮层在运行，先关闭它 |
| `extension disabled or service owner changed`、`extension disconnected` | 锁屏或扩展被禁用。恢复后关闭再打开「浮层」开关 |
| `initial placement timed out`、`Window placement timed out` | 浮层窗口 5 秒内没有显示。关闭再打开「浮层」开关重试 |

## 从源码构建

用 `bash scripts/build.sh overlay-gpui` 构建精美浮层，依赖见[从源码构建](building.md#精美浮层)。扩展是 JavaScript 源码，无需编译。
