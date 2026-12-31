---
description: "用 WebSocket 广播把弹幕、礼物等事件发送到 OBS 浏览器来源或自己的脚本。"
---

# WebSocket 广播

把弹幕、礼物等事件实时发送给 OBS 浏览器来源或自己的脚本。只想在桌面上看弹幕，用[弹幕浮层](/features/overlay)更简单。

## 开启 {#enable}

1. 打开「设置 → WebSocket 广播」。终端界面先按 `8`。
2. 在「访问令牌」中填写一串随机的长字符并保存。
3. 打开「启用 WebSocket 广播」，终端界面选择「WebSocket 广播」。

::: warning 一定要设置令牌
不设令牌时，你在浏览器中打开的任何网页都能读取广播内容。带令牌的地址等同于密码，不要分享，也不要出现在直播画面中。
:::

默认地址 `127.0.0.1:7391` 只允许本机连接。显示「启动失败」通常是端口被占用，把监听地址换成其他端口，例如 `127.0.0.1:7392`。

## 示例：在 OBS 中显示弹幕 {#example}

下面的网页显示最近 20 条弹幕、礼物和醒目留言，断线后自动重连。

1. 把代码保存为 `chat.html`，将 `TOKEN` 改为你的令牌。
2. 在 OBS 中添加「浏览器」来源，勾选「本地文件」，选择 `chat.html`。
3. 在直播间发一条弹幕，确认画面中出现。

```html
<!doctype html>
<meta charset="utf-8">
<style>
  body { margin: 0; font: 24px/1.5 sans-serif; color: #fff; }
  #log div { text-shadow: 0 0 4px #000; }
</style>
<div id="log"></div>
<script>
  const ADDR = "127.0.0.1:7391";
  const TOKEN = "你的令牌"; // 未设置令牌时写 ""
  const log = document.getElementById("log");

  function show(text) {
    const line = document.createElement("div");
    line.textContent = text; // 使用 textContent，避免观众发送的内容被解析为网页代码
    log.append(line);
    while (log.childElementCount > 20) log.firstElementChild.remove();
  }

  function describe(event) {
    const cmd = String(event.cmd || "").split(":")[0];
    const data = event.data || {};
    if (cmd === "DANMU_MSG" && Array.isArray(event.info)) {
      const user = Array.isArray(event.info[2]) ? event.info[2][1] : "";
      return `${user}：${event.info[1]}`;
    }
    if (cmd === "SEND_GIFT") return `${data.uname} 赠送 ${data.giftName} ×${data.num}`;
    if (cmd === "SUPER_CHAT_MESSAGE") {
      return `[SC ¥${data.price}] ${data.user_info?.uname}：${data.message}`;
    }
    return null; // 忽略其他事件
  }

  function connect() {
    let url = `ws://${ADDR}/ws`;
    if (TOKEN) url += "?token=" + encodeURIComponent(TOKEN);
    const ws = new WebSocket(url);
    ws.onmessage = (message) => {
      try {
        const text = describe(JSON.parse(message.data).event || {});
        if (text) show(text);
      } catch (_) {}
    };
    ws.onclose = () => setTimeout(connect, 3000);
  }
  connect();
</script>
```

没有显示时见[常见问题](/reference/troubleshooting#websocket)。

## 自己写客户端 {#client}

连接后直接开始接收，不用发送任何消息：

```text
ws://127.0.0.1:7391/ws?token=你的令牌
```

令牌中的特殊字符需要 URL 编码。程序断线后要自己重连，断线期间的消息不会补发。

每条消息是一个 JSON 对象，`room_id` 为直播间 ID，`event` 为 B 站的原始事件：

```json
{"room_id":12345,"event":{"cmd":"DANMU_MSG","info":[[],"你好",[67890,"用户",0]]}}
```

| 事件 | `cmd` | 常用字段 |
| --- | --- | --- |
| 弹幕 | `DANMU_MSG` | `event.info[1]` 正文；`event.info[2][1]` 昵称 |
| 礼物 | `SEND_GIFT` | `event.data.uname` 昵称；`event.data.giftName` 礼物名；`event.data.num` 数量 |
| 醒目留言 | `SUPER_CHAT_MESSAGE` | `event.data.message` 正文；`event.data.price` 金额（元）；`event.data.user_info.uname` 昵称 |

`cmd` 可能带后缀，如 `DANMU_MSG:4:0:2:2:2:0`，只比较第一个冒号前的部分。这些字段由 B 站决定，可能变化，使用前先判断是否存在。

包含[全局屏蔽词](/features/chat#blocklist)的事件不会发送。弹幕页的暂停、浮层和语音的设置不影响广播。

全部事件、请求头认证和断线规则见[广播协议说明](https://github.com/TarocchiLive/arcana-world/blob/main/docs/websocket-broadcast.md)。

## 让其他电脑连接 {#lan}

把监听地址改为 `0.0.0.0:7391`，其他电脑连接 `ws://这台电脑的局域网 IP:7391/ws?token=…`。

::: warning 局域网内的设备都能访问
广播内容不加密。务必设置随机的长令牌，不要把端口开放到公网。
:::
