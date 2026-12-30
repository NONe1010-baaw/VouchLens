# VouchLens 界面重构方案（待拍板）

日期：2026-12-29 · 依据：apple-design（HIG 原文 10 页已读）+ 现界面截图与 7 个界面源码文件 · 状态：**仅出方案与预览，源码未动**

> 2026-12-29 增补：按「面向 AI 测试」要求加入 **MCP 操作协议**，完整协议设计另见 `VouchLens-MCP操作协议.md`（9 个工具、双入口、版本协商、错误码、验证计划）。界面保留，只多 3 处联动（见 §三、§七）。

---

## 一、先看三项检查结果

**1) 模型文件：本机已齐（全部 ≤4B，已按"效果好"而不是"省工程"选型）**

| 模型 | 参数 | 能力 | 本机状态（~/models） | 用途 |
|---|---|---|---|---|
| Qwen3-VL-4B-Instruct（Q4_K_M + mmproj F16） | 4B | 文字 / 图片 / 视频 | 已存在，3,333,461,920 字节 | 视觉主力：截图、界面文字判定 |
| LFM3-Omni-2B（Q4_K_M + mmproj Q8_0） | 2.2B | 文字 / 图片 / 音频 / 视频 | 已存在，1,606,472,608 字节 | 原生听录音、看带声录屏 |
| Qwen3.5-4B abliterated | 4B | 文字 / 图片 / 视频 | 之前已有 | 快速备用 |

- 下载链接已写入 **`Resources/model_link.json`**：2 个推荐模型、4 个文件，每个文件带 `bytes` + `sha256`（已对现有文件实算核对）+ 按顺序的 `urls`（豆包 CDN → ModelScope → HuggingFace；LFM3 无 ModelScope 源，为 CDN → HuggingFace）。
- 应用启动/每次进设置时会读这份 JSON 对照 `modelsRoot` 检查「文件在不在 + 字节数对不对」，不对就显示缺失并可一键下载（下载时直接读 JSON 里的 `urls`）。

**2) 权限检查**

- 已用系统 API 在当前执行环境实测：麦克风 = 已授权、屏幕录制 = 已开启、辅助功能 = 已信任。
- 但 macOS 的隐私授权是**按 App** 记的（TCC 数据库不允许直接读），VouchLens.app 自己拿到没有必须由 App 自己查——现版本还没有这个能力，所以新版在设置窗口加「权限」区、并在缺失时在测试页顶部出提示条。
- Info.plist 里麦克风/屏幕录制/系统音频三条用途说明已齐。

**3) 两个已知问题（和界面一起修）**

- 端口 11435 目前被 16:46 手工冒烟测试遗留的 llama-server（PID 90487）占着——我自己的测试进程，不是别的软件；`EngineManager.stop()` 只杀自己启动的进程，`launch` 杀旧进程后不等端口释放就起新进程，所以上次 qwen3-vl-4b 首次判定失败（bind 失败）。
- 现在界面里的「取消」按钮是 `disabled(true)` 的死控件，永不生效。

---

## 二、对现有界面的 HIG 审查（摘要）

| 级别 | 问题 | 依据 | 改法 |
|---|---|---|---|
| High | 左栏 4 张卡片＋自造「测试台」标题＋副标题，右栏空状态又把功能说一遍；一屏信息重复三层 | `layout.md › Visual hierarchy`："Use progressive disclosure to make layouts cleaner and easier to interact with." | 去掉页内大标题（窗口标题已有 VouchLens），表单不再分卡片、只留字段与间距；空状态只说下一步一句 |
| High | 证据用「添加图片 / 添加音频 / 添加视频」三个同级按钮，其实是一件事 | `buttons.md`（一个动作一个入口）＋Simplicity | 合并成一个入口：拖放区，或点「＋ 添加」一次选多种媒体 |
| High | 模型缺失时只给文字提示"去设置检查，或运行 CLI `vouchlens models`" | `feedback.md`："Show people when a command can't be carried out and help them understand why." | 缺失时直接出提示条＋「下载」按钮，进度内联显示（`loading.md`：说明在加载什么、要多久） |
| Medium | 运行中「取消」按钮存在但永远禁用 | `feedback.md`（同上） | 要么做成真取消，要么别放。本方案做实：按钮运行中变「取消」 |
| Medium | 设置页把 10 多个路径/阈值（引擎路径、端口、上下文、ffmpeg、whisper、抽帧、温度…）和日常项平铺混排 | `settings.md › Best practices`："Minimize the number of settings you offer." | 设置独立窗口，分两段：「模型与权限」（常用）／「高级」（低频，折叠在一页） |
| Medium | 侧边栏底部放引擎状态，且设置和功能页并列在侧边栏 | `sidebars.md`："Avoid putting critical information or actions at the bottom of a sidebar."；`settings.md › macOS`："Include a settings item in the [App menu]… Avoid adding settings buttons to a window's toolbar" | 侧边栏只留「测试」「记录」；「设置…」（⌘,）走 App 菜单；引擎状态挪到模型选择旁边一个小圆点 |
| Low | 模型名带"（视觉主力，推荐）"这类长后缀、空状态罗列实现细节 | `writing.md` | 弹窗里只显示短名；说明文字放设置里 |
| — | 无障碍底子是对的：系统字体、系统语义色、判定有图标＋文字不只靠颜色 | `color.md`："Avoid relying solely on color…" | 保留；新稿补了实测对比度（见下） |

---

## 三、新界面（4 屏预览见 `docs/预览-*.png`）

**设计命题**：一屏只做一件事——左边写「我期望什么」，右边看「模型判了什么」。记忆点：左下「开始判定」到右上大号判定结论的对角走向，期望与结论面对面。

| 屏 | 内容 |
|---|---|
| 1 · 测试（有结果） | 左：标题(可选) / 期望结果(必填) / 操作步骤(可选) / 证据 chips＋「＋ 添加」；底部固定「模型」下拉＋引擎状态点＋**开始判定**。右：大号判定＋标题＋元信息＋「显示报告」；检查点卡片（徽标＋名称＋置信度／理由／引用证据）；证据缩略图 |
| 2 · 测试（空状态＋环境检查） | 顶部只在缺东西时出现橙色提示条：「模型 LFM3-Omni-2B 未下载 1.6 GB [下载]」「屏幕录制未授权 [去开启]」，全就绪就什么都不显示；左栏同一拖放区；右栏空状态一句下一步＋三色徽标图例 |
| 3 · 记录 | 侧边栏切到「记录」：左 296pt 列表（结论图标＋标题＋时间·模型），右复用同一结果视图；去掉原来只会建空壳的「载入到测试台」；AI（MCP）触发的判定在标题后带 **AI** 小徽标，运行中的 AI 判定实时插到列表顶部 |
| 4 · 设置 › AI 接入（独立窗口 ⌘,，第 3 分段） | 本地 MCP 服务开关＋状态「运行中 · 127.0.0.1:11436」；stdio 启动命令 `…/Contents/MacOS/vouchlens-mcp`＋「复制配置」；9 个工具名清单；一句用途说明（预览 `预览-4-设置-AI接入.png`） |
| 5 · 设置 › 模型与权限（第 1 分段） | 模型行＝名称＋能力标签＋描述＋状态（已就绪 / 未下载 1.6 GB [下载]，下载中变进度条）；权限行＝麦克风 / 屏幕录制 / 辅助功能＋状态＋[去开启]；第 3 分段「高级」＝原 10 项设置收一页＋「保存并应用」 |

**Token 与对比度（实测，系统语义色，深浅色自动适配，不写死 hex）**：背景 `windowBackgroundColor`(#1e1e20 深色) · 卡片 `controlBackgroundColor`(#2a2a2d) · 正文 白 88% = **13.09:1** · 次级 白 58% = **6.41:1** · 提示 白 48% = **4.55:1**（原稿 36% 只有 3.32:1，已改）· 强调 `accentColor` #0a84ff = **4.56:1**（按钮白字粗体 15pt 3.65:1 ≥3:1）· 通过 `green` 8.23:1 · 不通过 `red` 4.89:1 · 存疑 `orange` 8.10:1。

**字号/控件**：判定结论 21pt 粗体；标题 16–17pt semibold；正文 13pt；说明 12.5pt；标签 11.5pt；最小 11pt（桌面最小值 10pt✓）。控件高 28pt（下拉）/ 38pt（主按钮），≥ 桌面默认 28pt✓。

---

## 四、实施改动清单（拍板后执行）

**新增文件**
- （MCP 相关：`Sources/VTMCP/{ToolCatalog,MCPDispatcher,ControlDTO}.swift`、`Sources/VouchLensMCP/main.swift`（可执行 `vouchlens-mcp`）、`Sources/VTEngine/ControlServer.swift`、`Sources/VTEngine/RunCoordinator.swift` — 详见 `VouchLens-MCP操作协议.md` §12）
- `Sources/VTInfer/ModelLink.swift`：解析 `model_link.json`（models → files: path/role/bytes/sha256/urls）
- `Sources/VTInfer/ModelDownloader.swift`：按 urls 顺序下载到 `<file>.part`（支持 Range 续传、取消）、完成后校验字节数＋SHA-256（CryptoKit）再改名就位；发布进度（已下载/总大小/速度）；失败自动换下一个源
- `Sources/VTCore/PermissionChecker.swift`：麦克风（`AVCaptureDevice.authorizationStatus` / `requestAccess`）、屏幕录制（`CGPreflightScreenCaptureAccess` / `CGRequestScreenCaptureAccess`）、辅助功能（`AXIsProcessTrustedWithOptions`），以及打开系统设置对应面板的 URL
- `Sources/VTUI/EnvironmentStore.swift`：启动检查（模型文件存在＋大小 vs model_link.json；权限；引擎状态），供提示条和设置页共用
- `Sources/VTUI/NewBenchView.swift` / `NewResultView.swift` / `NewHistoryView.swift` / `NewSettingsWindow.swift` / `EnvBanner.swift`：新界面（都只依赖现有 AppState/TestRunner，不碰判定核心）

**修改文件**
- `Sources/VTUI/ContentView.swift`：侧边栏 2 项；去掉底部引擎 footer
- `Sources/VTUI/AppState.swift`：sidebar 枚举 2 项；接入 EnvironmentStore；`startRun` 改走 `RunCoordinator`（UI 与 MCP 共用排队/等待/取消）；删掉旧 SettingsView 入口
- `Sources/VTCore/Models.swift` / `Store.swift` / `Sources/VTEngine/CheckpointBuilder.swift`：`TestCase` 可选 `checkpoints`；`TestRun` 加 `source`(ui/mcp)、`client`；老库自动加列；有 checkpoints 用它，否则同现状
- `Sources/VouchLensApp/VouchLensApp.swift`：App 菜单加「设置…」⌘,，打开独立设置窗口（`Window("VouchLens 设置", id: "settings")`）并激活到前台
- `Sources/VTInfer/EngineManager.swift`：① `launch` 前等端口释放（最多 4s）；② `stop()` 清掉本端口上的 llama-server（不只自己 proc）；③ 复用分支要求 alias 一致（现状已是 alias 匹配，保持）
- 删除/替换：旧 `SettingsView.swift`、旧 `BenchView.swift`、旧 `ResultView.swift`、旧 `HistoryView.swift` 被新文件取代（或直接原地重写这几个文件，二选一，推荐原地重写避免新旧并存）
- `build.sh`：增加 `cp Resources/model_link.json "$APP/Contents/Resources/"`，并把新可执行 `vouchlens-mcp` 拷进 `$APP/Contents/MacOS/`
- `Package.swift`：新增 `VTMCP` 库与 `VouchLensMCP` 可执行 target
- `docs/`：保留 `界面预览.html` 与 5 张 PNG 作对照基线

**不改**：TestRunner / Prompts / VerdictParser / ReportWriter / Store / CLI 的判定逻辑与报告格式。

---

## 五、验证计划

1. `swift test` 现有 10 个用例全过 + 新增：model_link.json 解析、缺失/大小不符判定、sha256 校验、权限状态映射（≥4 个）
2. `./build.sh` → 前台启动 `build/VouchLens.app` → 截图对照 4 屏预览（深色；再切浅色各截一张确认适配）
3. 模型下载实测：临时改名 LFM3 的 mmproj（506 MB）→ 启动出现「未下载 0.5 GB [下载]」→ 点下载读 model_link.json 走 CDN → 进度 → 校验 → 恢复；中间停一次验证 .part 续传
4. 权限实测：新 App 首次真实状态显示（刚签名的 ad-hoc 包 TCC 可能显示未授权，看实际值并点「去开启」跳转是否正确）
5. qwen3-vl-4b、lfm3-omni-2b 各跑一次图片/音频/视频真实判定（CLI + App 各一次）
6. 退出 App 后 `lsof -iTCP:11435` 无残留；先跑一次旧进程占用场景验证自愈
7. MCP：按 `VouchLens-MCP操作协议.md` §13 跑 stdio / HTTP / 旧协议 / 未启动拉起 / 并发 / 下载 共 7 项

---

## 六、待你拍板（每项附推荐）

1. **导航**：主窗口侧边栏只留「测试 / 记录」，「设置…」放 App 菜单（⌘,）打开独立设置窗口（2 分段：模型与权限 / 高级）。**推荐：照此**。备选：设置继续做侧边栏第 3 项。
2. **证据输入**：三个「添加图片/音频/视频」按钮合并为「拖放区 + ＋ 添加」一个入口。**推荐：合并**。备选：保留三个按钮。
3. **环境提示位置**：只在缺失/未授权时出现在测试页左栏顶部（带下载/去开启），全部就绪时完全隐藏；设置窗口里随时可看。**推荐：照此**。
4. **下载行为**：按 model_link.json 的源顺序（CDN→ModelScope/HF），`.part` 续传，下载完校验 SHA-256 才就位，失败自动切源。**推荐：照此**。
5. **取消功能**：运行中主按钮变「取消」，取消即断开请求（必要时停引擎）。**推荐：做**。备选：不做取消，运行中按钮只显示「判定中…」。
6. **端口修复一并做**：EngineManager 启动前等端口释放、stop 清本端口 llama-server。**推荐：做**（否则 qwen3-vl-4b 首次跑还会失败）。
7. **MCP 部分（M1–M5，见协议文档 §14）**：双入口（stdio 桥＋App 内 `/mcp`）；9 个工具、不给截屏/点击/弹权限；默认开启仅本机；允许 AI 触发模型下载；允许传 `checkpoints`。**推荐全部照此**。

---

## 七、补充：MCP 操作协议（面向 AI 测试）

VouchLens 的定位是 **AI 测试的判定器**：AI 代理操作被测软件、产出证据，再把「期望结果 + 截图/录音/录屏路径」交给 VouchLens，拿回 通过/不通过/存疑 + 逐检查点理由 + 报告。为此新增 MCP server，界面原样保留并共用同一份记录：

- **双入口**：① `vouchlens-mcp` stdio 桥（打包在 `VouchLens.app/Contents/MacOS/`，新旧客户端通吃；App 没开时 `open -g` 后台拉起，不抢焦点不抢鼠标）；② App 内 `POST http://127.0.0.1:11436/mcp`（MCP 2026-07-28 无状态 Streamable HTTP）。
- **协议基线**：MCP 2026-07-28（无握手无会话、每请求 `_meta` 自带版本与能力、必须实现 `server/discover`、结果带 `resultType`、HTTP 必需头 `MCP-Protocol-Version`/`Mcp-Method`/`Mcp-Name`），并兼容 2025-11-25 的 `initialize` 客户端。
- **9 个工具**：`vouchlens_status`、`vouchlens_judge`（核心）、`vouchlens_run_wait`、`vouchlens_run_get`、`vouchlens_run_cancel`、`vouchlens_history_list`、`vouchlens_report_get`、`vouchlens_models_list`、`vouchlens_models_download`。
- **安全边界**：只绑 127.0.0.1 + Bearer token（`control.json` 0600）；不提供 shell / 任意文件读写 / 鼠标键盘 / 权限弹窗；`evidence.path` 只读传入的几个文件；除模型下载外全部本机。
- **状态**：判定并发 1、FIFO 队列 4、可排队可取消可等待；AI 触发的记录 `source:"mcp"` + `client`，界面「记录」里带 AI 徽标。

完整接口定义（输入/输出 JSON Schema、示例、错误码、时序、代码落位、验证）见 `VouchLens-MCP操作协议.md`。