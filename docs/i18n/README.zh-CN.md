<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="../assets/logo-light.png" />
  <img src="../assets/logo-light.png" alt="XyzCode Logo" width="88" />
</picture>

# XyzCode

### 仅 **9.5 MB** 的 100% 纯 Rust 原生 AI 专注工作台 —— 零 Electron、零 Node、零卡顿

**后台常驻管家 · 专注拍板台 (L2) · 6 档自定义思考强度 · 工作区/完全权限直选 · 27 种职业工作台 · 桌面悬浮数码蛋**

<p>
  <a href="../../README.md">English</a> ·
  <strong>简体中文</strong> ·
  <a href="./README.zh-TW.md">繁體中文</a> ·
  <a href="./README.ja.md">日本語</a> ·
  <a href="./README.ko.md">한국어</a>
</p>

<p>
  <a href="https://github.com/ZackO2o/XyzCode/releases/latest"><img src="https://img.shields.io/badge/版本-v1.0.0-0D9488?style=flat-square" alt="v1.0.0" /></a>
  <img src="https://img.shields.io/badge/单文件体积-9.58%20MB-10B981?style=flat-square" alt="9.58 MB" />
  <img src="https://img.shields.io/badge/100%25-纯%20Rust%20原创-DEA584?style=flat-square&logo=rust" alt="纯 Rust" />
  <img src="https://img.shields.io/badge/平台-Windows%20%7C%20macOS%20%7C%20Linux-3B82F6?style=flat-square" alt="多平台" />
  <img src="https://img.shields.io/badge/实机测试-94%2F94%20通过%20(0%20警告)-16A34A?style=flat-square" alt="94/94 通过" />
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/协议-MIT-64748B?style=flat-square" alt="MIT" /></a>
</p>

<p>
  <a href="https://github.com/ZackO2o/XyzCode/releases/latest"><strong>⬇ 下载全平台安装包</strong></a> ·
  <a href="#-一目了然的数据对比">数据对比</a> ·
  <a href="#-核心界面图文导览">图文导览</a> ·
  <a href="#-核心架构一图流">架构图</a> ·
  <a href="../../BUILDING.md">源码编译</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/hero-main-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="../assets/hero-main-light.png" />
  <img src="../assets/hero-main-light.png" alt="XyzCode 原生 GPU 工作台" width="100%" />
</picture>

<sub>内置「晴空瓷白」与「星夜冰川」双主题，破壳蛋品牌徽标随明暗自动切换。</sub>

</div>

---

## 为什么做 XyzCode？

市面上的桌面 AI 编程与生产力工具动辄打包 **400–600 MB 的 Electron**，刚打开就吃掉上 GB 内存；与此同时，用户要么在终端里一步步“当保姆”，要么对着一大堆 AI 改动盲目点同意。

**XyzCode** 从第一行代码起即采用 **100% 纯 Rust 原生架构**（`egui` GPU 渲染 + `tokio` 异步引擎 + 内置 SQLite WAL/FTS5 + 纯 Rust Git Worktree 引擎），彻底告别臃肿与卡顿：

- **真正轻量化、丝滑不卡顿**：桌面端正式版仅 **9.58 MB**（命令行 **5.88 MB**，完整压缩包仅 **7.73 MB**）；静默态 **0 连续重绘**，引入无锁版本号 `UiFrameCache`，空闲/悬停/打字帧 **0 次 SQLite 查询、0 磁盘写入**，启动探测全异步化。
- **后台常驻管家 + 专注拍板台 (L2)**：复杂任务自动派发到隔离 Git Worktree 静默跑完并完成 4 阶段验真，只在拍板台给你一张 `<= 450 字` 结论卡；**卡内可直接展开彩色真实改动 Diff**，支持 **全键盘极速拍板（`J/K/D/Y/R`）** 与 **15 秒「撤销合并」安全网**，再也不用盲拍板。
- **对话框直控「思考强度」与「执行权限」**：在输入框底栏一键切换 **模型 / 本机 CLI**、**6 档自定义思考强度（关闭极速 / 自动 / 轻量 / 标准 / 深度 / 极限）**、**执行权限范围（默认工作区 / 完全权限 / 仅只读）**，底栏实时展示 `tok/s`、上下文占比、缓存命中与执行步数。
- **不止写代码 —— 27 种职业自适应**：研发、**AI 视频制作（锚点圣经 + 可灵/即梦/Runway/Sora 适配 + 0-Token 质检 + `.srt`/`.csv` 导出）**、法务合同红蓝修订、产品、设计、金融、学术等 27 个职业自动匹配行家积木、模板与画布。

---

## 📊 一目了然的数据对比

| 核心维度 | **XyzCode v1.0（100% 纯 Rust）** | 常见 Electron AI IDE | 纯命令行 CLI Agent |
| :--- | :--- | :--- | :--- |
| **桌面端体积** | **9.58 MB**（含 CLI 压缩包仅 **7.73 MB**） | 350 – 600 MB | 20 – 80 MB（无图形界面） |
| **外部运行时依赖** | **零依赖**（单文件原生运行） | 内嵌 Chromium + Node.js | 依赖 Node / Python 环境 |
| **空闲重绘与数据库开销** | **静默 0 空转 · 空闲帧 0 SQLite 查询** | 渲染进程持续驻留 | 终端轮询刷新 |
| **代码规模与纯度** | **103 个 `.rs` · 70,516 行纯 Rust 原创** | TS/JS/C++ 混合 | TS/Python 混合 |
| **质量与编译红线** | **94 / 94 实机测试通过 · 0 编译警告** | 视版本而定 | 视版本而定 |
| **多任务并发隔离** | **原生 Git Worktree + 端口自动防撞车** | 手动切分支 | 单工作目录串行 |
| **拍板可信度与反悔机制** | **卡内直览真实 Diff + 15 秒一键撤销合并** | 盲目 Apply / 手动回滚 | 手动 `git reset` |
| **思考强度与权限直选** | **对话框直选 6 档思考 + 工作区/完全权限/只读** | 藏在深层设置页 | 仅靠命令行参数 |
| **本地密钥与隐私防线** | **PBKDF2 + Encrypt-then-MAC 加密保险箱** | 明文 `.env` 或云端同步 | 明文环境变量 |
| **支持操作系统** | **Windows x64 · macOS M系/Intel · Linux x64/ARM64** | 三端 | 三端 |

---

## 🎨 核心界面图文导览

### 1. 干净清爽的主工作台：模型 · 6 档思考强度 · 权限范围一目了然

打开即进入高留白编辑感主界面；底部对话框直观排列 **模型选择 · `思考:自动 ▾`（6 档自定义） · `工作区 ▾`（工作区默认 / 完全权限 / 仅只读） · 脱敏护盾 · 职业行家零件 · 9 大思维法 · 常驻管家**，最底栏同步展示 `tok/s` 与上下文窗口占比。

<table>
  <tr>
    <td width="50%"><img src="../assets/hero-main-light.png" alt="晴空瓷白浅色主题" /></td>
    <td width="50%"><img src="../assets/hero-main-dark.png" alt="星夜冰川深色主题" /></td>
  </tr>
  <tr>
    <td align="center"><strong>晴空瓷白（浅色）</strong></td>
    <td align="center"><strong>星夜冰川（深色）</strong></td>
  </tr>
</table>

---

### 2. 专注拍板台 (L2)：卡内真实 Diff 证据 + 15 秒撤销合并安全网

待拍板交付卡永远置顶，绝不藏在折叠菜单后面。按 `D` 或点击展开即可在卡内直接核验隔离 Worktree 的真实红绿代码改动；按 `Y` 放行合并后自动弹出 **15 秒可反悔撤销条**，按 `R` 直接聚焦写返工指示并自动升模重跑。

<table>
  <tr>
    <td width="50%"><img src="../assets/cockpit-l2-diff-light.png" alt="专注拍板台浅色 Diff 抽屉" /></td>
    <td width="50%"><img src="../assets/cockpit-l2-diff-dark.png" alt="专注拍板台深色 Diff 抽屉" /></td>
  </tr>
  <tr>
    <td align="center"><strong>卡内真实改动 Diff 与键盘极速拍板（浅色）</strong></td>
    <td align="center"><strong>卡内真实改动 Diff 与键盘极速拍板（深色）</strong></td>
  </tr>
</table>

---

### 3. 结构化富文本输出 · 语法着色分屏 Diff · 零污染 `/side`

支持流式思考过程抽屉、实时步骤清单（`update_steps`）、独立文档产物卡片（`create_artifact`）、可复制代码块、`file:line` 源码直跳、**按轮精确重答与编辑重发**、**一键导出纯净 Markdown / 独立 HTML 汇报稿**，右侧可随时拉出带行号与块级暂存/旁问的 Diff 审阅分屏。

<p align="center">
  <img src="../assets/chat-split-diff.png" alt="结构化输出与代码分屏审阅" width="100%" />
</p>

---

### 4. 27 种职业自适应 · 旗舰 AI 视频制作工作台与行家积木

覆盖研发、**AI 视频导演**、法务、金融、产品、设计、学术等 27 个行业：内置 **行家词典与口语一键升级专业表达**、**角色/场景 DNA 锚点圣经**、**可灵/即梦/Runway/Sora 目标方言**、**0-Token 交付质检** 以及一键导出 `.srt` 字幕 / `.csv` 分镜表 / 批量提示词。

<p align="center">
  <img src="../assets/ai-video-studio.png" alt="AI 视频职业工作台与行家积木" width="100%" />
</p>

---

### 5. 桌面悬浮数码蛋：高情绪价值伴侣 × 零打扰管家雷达

10 系 240 态手工釉艺数码蛋，支持桌面置顶悬浮 / 窗内右下角 / 关闭自由切换。平时陪你写代码、开启 25 分钟陪读专注钟、逛元宇宙牧场；一旦后台管家有任务通过验真或命中高危红线，**悬浮蛋立刻弹出 1 行雷达气泡**，支持直接一键同意、跳转看 Diff 或零污染 `/side` 桌面速问。

<p align="center">
  <img src="../assets/floating-egg-radar.png" alt="桌面悬浮数码蛋 L2 拍板雷达" width="100%" />
</p>

---

## 🏗 核心架构一图流

```mermaid
flowchart LR
  UI["原生 GPU 界面 (egui 60fps)<br/>无锁 UiFrameCache · 静默 0 SQLite"] --> ORCH["FocusOrchestrator（纯 Rust 核心）"]
  ORCH --> CHAT["管家/直聊流式引擎<br/>6 档思考 · /side 旁问 · 运行中插话"]
  ORCH --> WORK["并行隔离 Git Worktree 池<br/>端口防撞车 · 4 阶段实机验真"]
  WORK --> L2["专注拍板台 (L2)<br/>卡内 Diff · 15 秒撤销合并"]
  ORCH --> BRAIN["上下文银行 & 认识论长期记忆大脑<br/>SQLite WAL + FTS5 + 4 路 RRF"]
  ORCH --> SEC["安全保险箱 & 双向 MCP 协议栈<br/>PBKDF2 加密 · 全生态插件风险审计"]
  ORCH --> PET["悬浮数码蛋雷达 & 14 渠道通知<br/>GitHub 7 维防漏 · 贴心作息守护"]
```

---

## ✨ 全部能力速查清单

<details>
<summary><strong>点击展开全部 6 大能力支柱（27 职业 · 9 大思维法 · GitHub 防漏雷达 · 全生态插件市场 · 双向 MCP）</strong></summary>

1. **零摩擦冷启动与全模型适配**
   - 启动静默探测本机环境变量 Key（DeepSeek / OpenAI / MiniMax / Gemini / 智谱等）与本机 CLI 引擎（Claude / Codex / Gemini / Ollama），首页一键启用；未配 Key 时发送自动保留问题草稿，填完即自动发出。
   - HTTP 400 / 422 扩展参数自动降级重试，兼容任意 OpenAI `/v1` 接口与本地 Ollama。
2. **上下文银行与认识论长期记忆大脑**
   - `#快捷词` 跨会话秒调、`{{变量}}` 模板插槽、L0 抽丝剥茧提纯、5 版历史回滚。
   - 4 路 RRF 混合召回 + 45 条防记忆投毒规则 + 活体知识文档自动刷新 + 误记一键撤回与无损恢复。
3. **任务预言机 · 双模型赛马 Arena · Boomerang 接力**
   - 派单前 0-Token 预测耗时、消耗、一次通过率与风险；支持 `Step +1/+2` 条件连招预排。
   - 支持双 Worktree 同题赛马对比选优，以及 `Arch → Code → Review` 权限锁接力流水线。
4. **9 大经典思维法与个人复利手册**
   - 对话框直接点选：第一性原理、费曼学习法、奥卡姆剃刀、金字塔原理、二八法则、MVP、隔离盲审、规则消融、复利沉淀，附大白话解释。
5. **GitHub 7 维防漏雷达与 14 渠道通知中心**
   - 面向个人全账号或指定仓库自动分诊易遗漏的 PR / Issue，防刷屏聚合、一键延期。
   - 支持夜间免打扰 + 高危穿透，覆盖站内箱、Windows / macOS / Linux 原生桌面通知及 14 类主流推送渠道。
6. **全生态插件市场 · 加密保险箱 · 双向 MCP**
   - 兼容 MCP JSON、`plugin.json`、`SKILL.md`、VSIX 自由安装，未审查社区插件强制给出安全风险审计提醒。
   - 本地 PBKDF2 + Encrypt-then-MAC 加密 `secrets.vault`，Shell 仅按引用注入 `$XYZ_SECRET_*` 并自动脱敏。

</details>

---

## 🚀 10 秒下载与上手（支持 5 大系统平台）

前往 [**GitHub Releases**](https://github.com/ZackO2o/XyzCode/releases/latest) 下载对应系统的原生安装包：

| 系统 | 架构 | 安装包 | 包含内容 |
| :--- | :--- | :--- | :--- |
| **Windows** | x64 (`x86_64`) | `XyzCode-v1.1.0-windows-x64.zip`（**~7.9 MB**） | `xyzcode-studio.exe` + `xyzcode.exe`（内置 SHA-256 自动更新） |
| **macOS** | Apple Silicon (M1–M4) | `XyzCode-v1.1.0-macos-arm64.dmg` | `XyzCode.app` + `xyzcode` CLI |
| **macOS** | Intel (`x64`) | `XyzCode-v1.1.0-macos-x64.dmg` | `XyzCode.app` + `xyzcode` CLI |
| **Linux** | x64 (`x86_64`) | `XyzCode-v1.1.0-linux-x64.tar.gz` | `xyzcode-studio` + `xyzcode` + `.desktop` + `install.sh` |
| **Linux** | ARM64 (`aarch64`) | `XyzCode-v1.1.0-linux-arm64.tar.gz` | `xyzcode-studio` + `xyzcode` + `.desktop` + `install.sh` |

### 源码构建

```bash
git clone https://github.com/ZackO2o/XyzCode.git
cd XyzCode

# 运行全部 98 项测试（零警告）
RUSTFLAGS="-D warnings" cargo test --workspace

# 编译 LTO 极致轻量化正式版（桌面端 ~9.5 MB + CLI ~5.8 MB）
cargo build --release --bin xyzcode-studio --bin xyzcode
```

各平台本机一键打包脚本见 [BUILDING.md](../../BUILDING.md)。

### 高手常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl / Cmd + P` | 全局命令面板（支持中文、英文与拼音首字母，如 `pb` 拍板 / `key` 模型 / `hb` 导出汇报稿） |
| `Ctrl / Cmd + K` | 派发后台隔离 Worker 任务 / 双模型赛马 |
| `Ctrl / Cmd + \` | 展开 / 收起语法着色 Diff 与混合审阅分屏 |
| `Ctrl / Cmd + J` | 切换对话流 ↔ 原生块状终端 |
| `J / K / D / Y / R` | 专注拍板台键盘极速流：切卡 · 展开 Diff · 放行 · 返工 |
| `Esc` | 分层关闭弹窗 / 浮层 / 安全停止当前生成 |

---

## 🤝 公开合作者与贡献者 (Contributors)

XyzCode 坚持开源共建，欢迎一起写代码、提 Issue 与 PR！

<table>
  <tr>
    <td align="center">
      <a href="https://github.com/ZackO2o">
        <img src="https://github.com/ZackO2o.png?size=72" width="72" height="72" alt="ZackO2o" /><br />
        <sub><b>ZackO2o</b></sub>
      </a><br />
      <sub>发起人与主维护者</sub>
    </td>
    <td align="center">
      <a href="https://github.com/5JXZY">
        <img src="https://github.com/5JXZY.png?size=72" width="72" height="72" alt="5JXZY" /><br />
        <sub><b>5JXZY</b></sub>
      </a><br />
      <sub>合作者 · 原生 <code>agy</code> CLI 驱动</sub>
    </td>
  </tr>
</table>

<a href="https://github.com/ZackO2o/XyzCode/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=ZackO2o/XyzCode" alt="XyzCode Contributors" />
</a>

想一起参与共建？欢迎直接提交 [Issue](https://github.com/ZackO2o/XyzCode/issues) 或 [Pull Request](https://github.com/ZackO2o/XyzCode/pulls)！

---

## 📄 版权与协议

Copyright (c) 2026 **XyzCode**. 基于 [MIT 协议](../../LICENSE) 开源。
全项目 100% 纯 Rust 独立原创编写，零外部脚本运行时依赖。
