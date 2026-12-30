# VouchLens 发布与曝光清单

目标：让需要「AI 写代码之后的验收判定」的人能找到、看懂、敢试，并愿意 star / 提 issue。

## 1. 仓库元数据（GitHub 网页上填）

- **Description（EN）**：`Local, offline visual acceptance judge for AI-built apps: screenshots/audio/video → pass/fail/uncertain verdicts with reasons, MCP server for AI agents, macOS.`
- **Description（ZH 备选）**：`本机离线的 AI 软件验收判定器：截图 / 录音 / 录屏 → 带理由的通过 / 不通过 / 存疑，内置 MCP 服务器。`
- **Topics**：`ai-agents`, `mcp`, `mcp-server`, `visual-testing`, `acceptance-testing`, `llm-as-a-judge`, `vlm`, `local-first`, `offline`, `macos`, `swift`, `swiftui`, `llama-cpp`, `qwen`, `qa-automation`, `ai-testing`, `computer-use`, `screenshot-testing`。
- **Website**：留空或指向 README；**Social preview**：上传 `assets/social-preview.png`（1280×640）。
- 开启 **Discussions**（Q&A / Show and tell），Issues 保留 bug / feature 两个模板。
- 关闭不需要的 Wiki，让信息集中在 `docs/`。

## 2. 仓库内已经准备好的素材

- `assets/banner.svg`：README 顶部横幅。
- `assets/social-preview.png`：社交预览图（由 `assets/social-preview.svg` 用无头 Chrome 渲染，可改 SVG 后重渲染）。
- 真实界面截图：`docs/截图-0.0.1-*.png`（0.0.1 界面；待本机替换运行中的旧版后，用 VouchLens 0.0.3 重截并去掉权限横幅）。
- 基准：`bench/README.md` + `bench/results/`（9 条标注用例，qwen3-vl-4b 7/9）。
- 发布工作流：`.github/workflows/release.yml`（推 `v*` 标签自动构建 zip + sha256 并建 Release）。

## 3. 首次发布步骤

1. 在 GitHub 新建空仓库 `NONe1010-baaw/VouchLens`（不要勾选 README / .gitignore / License）。
2. 本机推送：`git remote add origin git@github.com:NONe1010-baaw/VouchLens.git && git push -u origin main --tags`（需先解决本机 github.com 网络或改用 GitHub Desktop）。
3. 在 Actions 里确认 CI 通过；给 `v0.0.3` 标签触发一次 Release 工作流，检查 zip 与 sha256 附件。
4. 在 Release 说明里写清：ad-hoc 签名、未公证，首次打开需右键「打开」或 `xattr -dr com.apple.quarantine /Applications/VouchLens.app`。
5. 填好第 1 节的 Description / Topics / Social preview，再对外分享。

## 4. 曝光渠道与顺序（先英文后中文，或同日）

1. **Show HN**：标题突出「offline / local / MCP / verdicts with reasons」而不是堆技术栈；正文讲清与 Playwright、Midscene.js、computer-use agent 的差异，附 9 条基准的真实数字（包括失败的 2 条）。
2. **Reddit**：r/LocalLLaMA（本机 ≤4B 模型 + llama.cpp 视角）、r/macapps（Mac 工具视角）、r/ClaudeAI / r/ClaudeCode（MCP 工具视角，注意许可证限制 Anthropic 产品使用，避免误踩）、r/QA / r/softwaretesting（验收视角）。每个社区分开写角度，不复制粘贴。
3. **中文渠道**：V2EX「分享创造」、少数派、即刻、B 站（1–2 分钟录屏：截图/录屏 → 调用 MCP → 得到判定和报告）、小红书（Mac 工具向）。
4. **MCP 生态目录**：awesome-mcp-servers、Smithery / MCP registry 类目录提 PR 或提交条目。
5. **后续内容**：写 1 篇「怎么用本地 4B 模型做视觉验收」的技术文章（含失败案例），比反复发推广更可持续。

## 5. 什么会直接影响 star 转化

- 首屏 10 秒内看懂：是什么、和谁不一样、离线、≤4B、有报告。README 现有横幅 + 徽章 + 对比表 + 60 秒 demo 已覆盖。
- 信任感：CI 徽章真绿、基准数字诚实（7/9，写明失败原因）、局限写清楚。
- 低门槛：Release 可直接下 zip；模型下载有一键和多源回退。
- 跟进：前 48 小时及时回 Issues / Discussions；记录问题并修，不改口硬拗。

## 6. 观察指标

- star 增速（发布后 24h / 7d / 30d）、README 转化（页面访问 → star）、Release 下载量、Issue / Discussion 数量与类型、CI 失败率。
- 如果 7 天内 star 很少，优先检查：首屏是否让人看懂、演示是否够直观（补 GIF/短视频）、目标社区是否选错。
