// 拾念 · iPhone Edition 演示数据（对齐桌面端真实数据结构 Summary / Detail / Project / Task）
window.SHINIAN_IPHONE_DATA = {
  clipboardCandidate: {
    text: "SQLite WAL 模式下在 iOS 沙盒挂起前需完成 checkpoint，避免后台恢复时锁竞争 #iOS架构 #SQLite",
    source: "Safari · Apple Developer Docs"
  },
  projects: [
    { id: "p-ios", name: "拾念 iOS 移植", color: "#2563eb", count: 8, summary: "跨平台核心库复用与单手触控交互设计" },
    { id: "p-agent", name: "个人 Agent 工作流", color: "#8b5cf6", count: 14, summary: "常用 Prompt 模板与本地知识检索接入" },
    { id: "p-read", name: "年度阅读与思考", color: "#10b981", count: 19, summary: "书摘卡片、反例推演与周期回顾" }
  ],
  items: [
    {
      id: "it-1",
      title: "iPhone 端如何替代桌面全局热键与选区闪存？",
      content: "桌面端依赖 Ctrl+Alt+I 浮窗与 Ctrl+Alt+C 选区闪存，但在 iOS 沙盒内无法监听全局键盘。\n\n移动端最顺手的三个捕获入口：\n1. App 启动时非打扰式「剪贴板智能横幅」一键入库；\n2. 系统分享菜单（iOS Share Extension）接收网页、图片与 PDF；\n3. 锁屏组件 / 操作按钮（Action Button）通过 URL Scheme 直达底部快速记录抽屉。",
      type: "想法",
      status: "inbox",
      starred: true,
      question: "open",
      project: "p-ios",
      tags: ["iOS架构", "交互设计"],
      source: "本机记录",
      created_at: "今天 19:42",
      why: "待解问题",
      summary: "梳理 iOS 无全局热键限制下的三种替代捕获路径：剪贴板智能检测、系统 Share Sheet 与锁屏/操作按钮直达。",
      thoughts: [
        { kind: "延续", at: "今天 20:05", text: "剪贴板读取可以通过 UIPasteboard.general.hasStrings 先做轻量判断，避免频繁弹出系统粘贴提示。" },
        { kind: "结论", at: "今天 20:18", text: "首版先落地 App 内中央「+」抽屉与手动粘贴按钮，体验最可控。" }
      ]
    },
    {
      id: "it-2",
      title: "代码重构审查与边界漏洞排查 Prompt",
      content: "请你作为资深 {{语言}} 工程师，重点审查以下关于「{{模块}}」的改动：\n1. 并发读写与错误恢复路径是否安全；\n2. 是否影响现有跨平台序列化兼容性；\n3. 给出不超过 3 条可直接落地的最小修改建议。",
      type: "Prompt",
      status: "active",
      starred: true,
      question: "none",
      project: "p-agent",
      tags: ["Prompt", "代码审查"],
      uses: 26,
      source: "快速调用库",
      created_at: "今天 16:15",
      why: "高频复用 · 26次",
      summary: "带 {{语言}} 与 {{模块}} 双变量的代码安全与兼容性审查模板，支持手机端填词后一键复制发给 AI。",
      thoughts: []
    },
    {
      id: "it-3",
      title: "2026-12-30 日记",
      content: "09:30 晨间梳理：把年底前要收尾的两项核心任务排了优先级。\n\n14:20 实测用 Windows 主机配合局域网 Mac mini 远程编译 Tauri v2，SSH 免密打通后工具链不到一分钟就装齐了。\n\n20:55 开始先在 doc/iphone 下打磨移动端交互原型，确保和桌面端代码互不干扰。",
      type: "日记",
      status: "active",
      starred: false,
      question: "none",
      project: "p-ios",
      tags: ["双机协同", "日常"],
      source: "今日日记",
      created_at: "今天 20:55",
      summary: "记录双机 SSH 远程编译环境打通与 iPhone 原型先行设计的推进过程。",
      thoughts: []
    },
    {
      id: "it-4",
      title: "SQLite FTS5 + 双字切分混合检索策略笔记",
      content: "长词走 FTS5 倒排索引保证毫秒级响应，2 字以内的中文短词回退到双字索引（Bigram）或子串匹配，避免中文分词漏召回。\n\n```sql\nSELECT id, snippet(items_fts, 0, '[', ']', '…', 16)\nFROM items_fts WHERE items_fts MATCH ?1\nORDER BY rank LIMIT 30;\n```",
      type: "代码",
      status: "active",
      starred: false,
      question: "none",
      project: "p-ios",
      tags: ["SQLite", "检索"],
      uses: 9,
      source: "桌面端同步",
      created_at: "昨天 21:10",
      next_review: "今天到期",
      why: "回顾到期",
      summary: "结合 FTS5 索引与短词子串兜底的本地全文检索实现要点，iOS 端可直接复用同一套 Rust 查询模块。",
      thoughts: [
        { kind: "证据", at: "昨天 21:40", text: "实测 1.2 万条记录在 M1 / A17 设备上冷查询耗时均小于 4ms。" }
      ]
    },
    {
      id: "it-5",
      title: "《思考，快与慢》关于锚定效应的读书摘录",
      content: "人们在做估算时总是过度依赖最先拿到的初始数字（锚点），即使明知这个数字是随机生成的，事后的向上或向下调整也往往不足。\n\n在产品排期和架构评估时，先独立写下判断再看他人估时，能有效减少锚定偏差。",
      type: "资料",
      status: "active",
      starred: true,
      question: "open",
      project: "p-read",
      tags: ["读书笔记", "决策"],
      source: "PDF 原件提取",
      created_at: "3天前",
      next_review: "今天到期",
      assets: ["思考快与慢_第11章摘录.pdf (1.8 MB)"],
      thoughts: [
        { kind: "反例", at: "2天前", text: "在经验高度标准化的重复性工程任务中，历史基准值反而是有益锚点。" }
      ]
    },
    {
      id: "it-6",
      title: "周报复盘结构化输出模板",
      content: "## 本周关键进展 ({{周次}})\n- 核心交付：\n- 关键认知突破：\n\n## 遇到的问题与根因\n- 阻碍点 ({{重点模块}})：\n\n## 下周最重要三件事\n1. ",
      type: "模板",
      status: "active",
      starred: false,
      question: "none",
      project: "p-agent",
      tags: ["复盘", "模板"],
      uses: 14,
      source: "桌面端同步",
      created_at: "12/24",
      thoughts: []
    }
  ],
  suggestions: [
    {
      id: "sg-1",
      itemId: "it-1",
      kind: "question",
      reason: "检测到标题与正文包含明确探索性问句，建议保持「待解问题」追踪并关联到《拾念 iOS 移植》",
      actionLabel: "确认归入项目"
    },
    {
      id: "sg-2",
      itemId: "it-4",
      kind: "merge",
      reason: "与剪贴板待存条目同属 #SQLite 主题（重合度 78%），可在整理时合并为完整移动端数据库规范",
      actionLabel: "标记待合并"
    }
  ],
  tasks: [
    { id: "tk-1", text: "确认 iPhone 原型各页面交互细节与底栏布局", done: false, itemTitle: "iPhone 端如何替代桌面全局热键", due: "今天 21:30", bark: true },
    { id: "tk-2", text: "隔离根目录 Cargo.toml 中的 Windows 专属依赖", done: false, itemTitle: "拾念 iOS 移植", due: "明天 10:00", bark: false },
    { id: "tk-3", text: "打通 Windows 到 Mac M1 Pro 的 SSH 免密与 Tauri 环境", done: true, itemTitle: "2026-12-30 日记", due: "已完成", bark: false }
  ],
  reminders: [
    { id: "rm-1", title: "回顾：SQLite FTS5 混合检索策略笔记", due: "今天 21:00 · 已到期", repeat: "不重复", method: "应用内 + Bark 推送", state: "due", itemId: "it-4" },
    { id: "rm-2", title: "周五晚间周报自动汇总生成", due: "周五 17:30", repeat: "每周", method: "Bark 推送到 iPhone", state: "upcoming", itemId: "it-6" }
  ],
  conflictDemo: {
    title: "周六读书会安排",
    base: "时间：周六下午三点 · 社区书房",
    local: "时间：周六下午两点 · 二楼露台（iPhone 离线修改 · 10:32）",
    remote: "时间：周六下午四点 · 社区书房（Windows 桌面端 · 09:18）"
  },
  settings: {
    libraryPath: "iPhone 本地沙盒 / Documents / Library / items.db",
    dbSize: "18.4 MB（含 64 张离线图片与 3 份 PDF 原件）",
    backupPreset: "阿里云 OSS",
    backupEndpoint: "https://oss-cn-hangzhou.aliyuncs.com",
    backupBucket: "shinian-personal-vault",
    backupPrefix: "shinian",
    backupAccessKey: "LTAI5t8x9KmP2vQ7****",
    backupSecretKey: "••••••••••••••••••••",
    backupEncryptPass: "••••••••••••",
    backupInterval: "30 分钟",
    llmProvider: "DeepSeek",
    llmBaseUrl: "https://api.deepseek.com/v1",
    llmModel: "deepseek-chat",
    llmApiKey: "sk-9f82a3c1****************",
    barkUrl: "https://api.day.app/AbCdEfGh123456/",
    barkGroup: "拾念提醒",
    showReviewNav: true
  }
};
