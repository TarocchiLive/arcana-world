# 质量门槛与基线

## 可重复的评估

1. 使用同一源码、工具链和输入，改动前记录观察，改动后重跑相关包与调用方，使用 `go test -race -count=1`。原生适配层用 `make check-gui`。按改动范围选择，不能用默认 Go 测试代替带标签的原生测试。
2. 从仓库根运行以下隔离步骤。诊断应成功且不创建数据。终端内用 2、5、8、9 查看弹幕、账号、设置、操作记录，q 后回车取消，再 q、右、回车确认退出。运行中另开实例以同目录保存默认界面应被拒绝，退出后重试应成功。

```sh
mkdir -p .local
d=$(mktemp -d .local/quality.XXXXXXXX)
go build -o "$d/arcana-world" ./cmd/arcana-world
client() { "$d/arcana-world" --config-dir "$d/state" --credential-backend memory "$@"; }
client --doctor && test ! -e "$d/state"
mkdir -m 700 "$d/state"
printf '%s\n' '{"obs_auto_connect":false,"obs_auto_stream":false,"update_check_disabled":true,"proxy":"http://127.0.0.1:1"}' > "$d/state/config.json"
client --lang zh-CN --tui
client --lang en --tui
client --default-tui
```

3. UI 用 120×36 中文和 40×20 英文 PTY 覆盖常规、手机宽度与异常，核对实际输出与退出状态；窄终端不是原生手机应用。涉及平台操作时用本地 HTTP/WS 及虚构账号。性能改动固定样本记录前后耗时与分配。独立评审无未解阻断项，验收条件全部通过才提交。未运行的场景写明边界。

## 初始基线 e55e959

Linux amd64，Go 1.27.4。核心抽样命令：`go test -race -count=1 ./internal/{app,store,tui,bili,obs,journal,i18n,danmaku}`，8/8 包通过。最小版只读诊断、目录锁冲突与释放通过。启动和历史查询使用独立数据，不连接真实平台。

| 场景 | 测量方法 | 初始结果 |
| --- | --- | --- |
| 恢复账号 | 预存 UID 7，离线身份接口返回同 UID 新昵称；分别允许和拒绝写账号。比较账号名及启动前后配置文件标识。 | 允许写时配置被替换；拒写时未登录；失效身份被拒绝 |
| 刷新房间 | 房间 202 主体有效，标签返回业务错误 | 直播页无房间 |
| 手动检查更新 | 设置页选中检查更新，代理指向未监听的本机端口，查看通知及操作记录 | 两种宽度均无失败反馈 |

## 迭代验收

R01：`go test -race -count=1 ./internal/{tui,app,store,bili,obs}` 通过。两种尺寸各验证可写、拒写、失效、拒写下重试、切换 7 → 8 共 10/10 通过。前四种均未替换配置；失效身份未登录，成功恢复显示新昵称且保存的旧昵称未变。最小版 PTY 退出取消、目录锁互斥和退出后重开通过。独立评审通过。

R02：`go test -race -count=1 ./internal/{tui,app,bili,i18n}` 通过。两种尺寸共 16/16 PTY 场景通过：直播中及未开播遇标签错误仍可进入正确的确认框，未知标签零写入，重试后可编辑，空列表可添加，主体首次失败和再次失败、标签修改后回读失败与平台拒绝均符合预期。临时模型验证同房、换房、停播、主体失败、取消 5/5；最小版未登录保护和独立评审通过。

R03：`go test -race -count=1 ./internal/{tui,app,bili,i18n}` 通过。两种尺寸 38/38 PTY 场景通过。切换后直接回车零请求，新稿只到新目标；同房失败重试保留原文。覆盖删除当前与其他账号、切换取消与失败、重新验证、换房、首次房间失败后重试。最小版双语帮助、访客草稿、文档单页渲染通过。复审通过。

R04：`go test -race -count=1 ./internal/{tui,i18n}` 和终端指南单页渲染通过。120×36、120×20、40×20、40×16 PTY 覆盖翻页、回车、空格、滚轮、可见行点击、缩放、调整尺寸、快速按键、聊天和弹窗。滚离退出开关首次回车零改写，再次回车正常切换；删除账号后翻页激活 6/6 通过。复审通过。

R05：`go test -race -count=1 ./internal/{tui,i18n}` 和升级指南单页渲染通过。最小版两种尺寸分别验证离线手动警告、操作记录和启动静默。离线可控的 12/12 PTY 序列通过：限流、超时、自动与手动合并、连续手动、最新、发现更新后失败再成功。连续请求仅一次查询一次反馈；成功确认无需更新后旧提示清除。独立评审通过。

R06：相关包 `go test -race -count=1 ./internal/{app,tui,overlay,presentation,danmaku,store}` 通过（presentation 无独立测试），`make check-gui`、`make gui` 和屏蔽词指南单页渲染通过。两种后端协议 × 三种模式 × 11 次状态检查，66/66；两种尺寸 PTY 改词 12/12。合并消息与资料行号、预览子进程异常恢复通过。Xvfb 实拍精美浮层命中隐藏、删除恢复；未实拍 Wayland 原生浮层。独立复审通过。

R07：`cargo fmt --check -p arcana-gui`、`cargo clippy --locked -p arcana-gui --all-targets -- -D warnings`、`make check-gui`、`make gui`、`go test -race -count=1 ./internal/bili`、弹幕文档渲染通过。Xvfb 原生界面 + 进程内协议本地回执 16 组通过：成功、失败重试、取消、改稿、跨页、换账号换房、重复提交、40/41 字符及空白；另注入 GPUI 组合输入，预编辑禁发，提交中文后可发。独立复审通过。

R08：`make check-gui`、`make gui`、GUI 范围的 Rust fmt/clippy 和帮助页渲染通过。Xvfb 实测 800×560 高缩放从看不到输入到能滚动 8 条样例、暂停恢复、打开名单、发送多行文字并切页。1280×720 中文、1320×850、900×1220 竖屏、2400×1520 横屏、动态调整大小、拒绝重试、未登录禁发和开播分区校验均通过。独立复审通过。

R09：`go test -race -count=1 ./internal/{tui,app,danmaku,tts,overlay}`、`make check-gui`、`make gui` 通过。合成输入为 65 条中 2 条可播，修复前三条消费路径均只收到第 65 条，修复后均收到第 1、65 条。63/64/65/129/158 条及阻塞队列共 18 组通过；实测阻塞时 130 条有 5 条排队、125 条记为队满跳过。撤回、空洞、迟到结果、续读失败恢复、清队列、静止修订追赶通过。PTY 核对队列计数和缺少组件错误；离线记录合成与播放输入，未调用云服务。独立评审通过。

R10：`go test -race -count=1 ./internal/{store,app,tui,bili,obs,i18n}`、`make proto`、`make check-gui`、`make gui`、`make check-rust`、排障单页渲染通过。两尺寸终端 14 组异常未改写配置及已有凭据，另测退出失败明确报告、10 组账号恢复与切换；Xvfb 桌面/竖屏验证缺失、损坏、重试按钮及验证成功但房间失败，已验证身份可发弹幕。两份独立评审通过。

R11：`go test -race -count=1 ./internal/{store,app,tui,i18n}`、`make check-gui`、`make gui`、数据指南渲染通过。首次读账号失败时，auto 明文记录由 0 到 1，重复访问仍只有 1；两次成功写入时显式 file/memory 保留启动及两次保存提醒。PTY 验证广播、OBS、语音异常与未访问后端不创建文件，Xvfb 中英文操作记录保留原错误。复审通过。

R12：`go test -race -count=1 ./internal/{journal,store,tui,app}`、`make check-gui`、`make gui` 通过。暂停凭据删除时，默认界面写入从成功后丢失变为拒绝，第二个进程也被拒绝；结束后可写，重复退出保留新配置。临时竞态用例覆盖日志失败、前序关闭失败、凭据和文件失败后重开重试。双尺寸 PTY、Xvfb 验证正常清除、部分失败、保留无关文件和锁，错误确认不清除。独立评审通过。

R13：`make check-gui`、`make gui`、`cargo fmt -p arcana-gui -- --check`、GUI Clippy 与数据指南渲染通过。Xvfb 中英文桌面、窄横屏与竖屏：清除失败由直接退窗改为显示原因和恢复提示，按钮、快捷键或信号退出返回 1；修复原目录中模板或凭据后重试成功返回 0。错误确认保留文件；失败页不再修改新配置。带竞态检测的延迟删除同时覆盖迟到通知、重复点击、退出键和 SIGTERM。两份独立评审通过。

R14：`go test -race -count=1 ./internal/{store,journal,tui,app,i18n}`、`make check-gui`、`make gui`、GUI fmt/Clippy、数据指南渲染通过。中英文 PTY 共 8 组、Xvfb 4 组冲突并重试：同一模板冲突下，历史、日志由丢失变为保留，凭据、索引与占用对象保留；修复后清除成功。临时竞态用例覆盖 9 种固定路径的两种语言、删除途中新增冲突后的部分完成与恢复、锁争用和日志故障。独立评审与复核通过。

R15：`make check-gui`、`make gui`、GUI fmt/Clippy 通过。Linux Xvfb 2× 缩放，400 逻辑像素宽底栏省略项英文 6→0、中文 2→0；双语逐页点击 16 项，选中区域顺序正确，按钮保持单行 44px。320 像素宽验证短名与悬停全名；检查 379/380、579/580、900/901 边界、矮窗口弹幕输入与桌面侧栏。独立评审通过。

R16：`make check-gui`、`make gui`、GUI fmt/Clippy 通过。Xvfb 中英文真实窗口与本地回执：400×280 可见单行记录由 0 到 3，320×280 最新行完整，400×610 标题不再折行。空状态、Home/PageDown/End、多行、OBS 失败、直播分区提示、返回弹幕与桌面布局通过。两种语言在隔离剪贴板逐字比对：暂停快照 35 条，恢复后 36 条并显示最新错误。两份独立评审通过。

R17：`make check-gui`、`make gui`、GUI fmt/Clippy 通过。Xvfb 中英文原生窗口实测账号、OBS、广播异常及本地回执；400×280、320 宽、竖屏和桌面下最新提示可见，底部操作记录可点击。三条及重复警告按原顺序全部复制；中英文详情可展开、滚到结尾并关闭，混合长文复制 681 字符。暂停与恢复复制仍为 35/36 条。独立评审与复审通过。

R18：`go test -race -count=1 ./internal/{store,tui,app,i18n}`、`make check-gui`、`make gui`、数据指南渲染通过。12 个合成账号、4 项服务凭据的 strace：正常 file 读取/重写从 16/16 变为 1/0；损坏 auto 从 16/0 到 1/0。双语 PTY 的 file/auto、0/3 账号共 8 组恢复建议由 4 或 7 次减至 1 次。Xvfb 双语保留原件、索引与历史，修复后重试通过；空对象、缺失文件、独立密钥环错误、路径冲突、并发清除与独立评审通过。

R19：`make check-gui`、`make gui`、GUI fmt/Clippy 与独立评审通过。Xvfb 两种语言在 320/400 宽实际点击系统、浅色、深色共 12 次，配置值匹配，深色重启保留。账号和品牌跳转正确，保存失败不切换且可重试。离线拦截双语更新按钮请求共 4 次，均为预期官方链接。另核对 379/380、479/480、600 和桌面。

R20：`make check-gui`、`make gui`、GUI fmt/Clippy、升级指南渲染通过。带竞态检测的原生桥和本地检查回调，Xvfb 桌面、窄窗口覆盖 11 组：中英文超时、取消、首次失败、新版替换、无新版、失败后重试、三种启动迟到和非官方链接。捕获顶栏与设置页打开目标、逐项复制记录；失败不清已知链接，无新版后清空，迟到结果不写记录。复审通过。全局审视另用本地服务验证移除当前账号后监听身份为空，旧代次无法发送。

R21：`make check-gui`、`make gui`、GUI fmt/Clippy、`go test -race -count=1 ./internal/{tui,bili,danmaku}`、弹幕指南渲染通过。Xvfb 与回环 TLS 服务实测关闭接收后发送由 0 次变为 1 次，接收断线仍可发送到 UID 42、房间 202。验证拒绝重试、重复回车、编辑中回执、按钮、40/41 字和空白；错误身份、无房间、错误房间、监听目标冲突和旧代次无请求。另以隔离 GPUI 组词探针验证未提交的 ni 不发送。两份独立评审通过。
