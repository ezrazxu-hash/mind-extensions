# 拾念｜桌面端详细设计

[产品需求文档](./idea_collector_prd.md) · [工作台原型](./idea_collector_ui.html#P03) · [快捷键体验](./idea_collector_ui.html#P01)

本文面向 Windows 单用户版开发与测试。V0 交付可靠捕获和找回，V1 增量交付管理、提醒、本地规则与存档，V2 只定义接入边界。功能与验收以 [PRD](./idea_collector_prd.md#scope) 为准。下文的接口、表结构、依赖和调优参数是拟议实现，尚未完成桌面实测。

[桌面入口](#desktop) · [工作台](#workspace) · [存储与搜索](#storage) · [Agent](#cli) · [库管理](#library) · [V1](#v1) · [验证](#test)

## 1. 总体架构

拾念采用 Tauri 2 构建桌面客户端。Vue 负责界面，Rust 负责桌面系统集成和核心业务，SQLite 保存本地记录。工作台、快速输入浮窗和命令行共用同一套记录读写逻辑。

### 1.1 调用关系

```text
主工作台 / 快速输入浮窗 / 设置窗口（Vue 3 + TypeScript）
    │ Tauri IPC
    ▼
桌面系统层（Tauri 2 + Rust）
    │
    ▼
核心业务层（Rust） ◀── CLI（Rust） ◀── JSON ── Agent Capture Skill
    │ rusqlite
    ▼
本地记录库（SQLite）
```

### 1.2 各层职责

| 层次 | 职责 |
| --- | --- |
| 界面层 | 展示三栏工作台，处理视图切换、搜索输入、记录选择、详情编辑、快速输入和保存反馈 |
| 桌面系统层 | 管理托盘、全局快捷键和独立浮窗，读取剪贴板，获取来源应用，处理窗口焦点恢复 |
| 核心业务层 | 统一处理记录保存、查询、编辑、归档、恢复和数据迁移，供桌面端与 CLI 调用 |
| 存储层 | 在本地 SQLite 库中持久化记录，支持全文检索 |

### 1.3 三种记录入口

| 入口 | 调用过程 |
| --- | --- |
| 剪贴板闪存 | 用户按下全局快捷键后，桌面系统层读取剪贴板，调用核心业务层保存。提交成功后显示短暂提示，原窗口保持焦点。 |
| 快速输入 | 全局快捷键唤起独立浮窗。用户提交后，浮窗通过 Tauri IPC 请求保存。成功后关闭浮窗并恢复原窗口焦点，失败时保留输入供重试。 |
| Agent | Capture Skill 通过标准输入向 CLI 提交 JSON。CLI 直接调用核心业务层，通过标准输出返回机器可读结果。成功结果包含记录 ID，整个过程无需打开工作台。 |

三个入口都以本地提交成功为保存成功的依据。具体业务规则见 [PRD 第 4 节](./idea_collector_prd.md#rules)，命令行输入输出见 [PRD 第 5 节](./idea_collector_prd.md#agent)。

### 1.4 初版实现原则

**先跑通捕获、事务保存、找回和恢复。** V0 用一个 Rust 核心库、桌面和 CLI 两个入口、一个 SQLite 文件。各业务模块直接调用函数。第 4 节是后续开发说明，V0 不建空表、不启动调度器，也不预置插件系统、通用事件总线或规则解释器。

| 哪些内容会变化 | 放在哪里 | 修改方式 |
|---|---|---|
| 用户偏好 | P05 本地配置 | 库路径、快捷键、采集偏好和 Agent 授权由用户修改。首次使用填默认值，升级补缺失字段，授权缺失或无效一律关闭 |
| 性能和交互参数 | 各模块的具名默认值 | 搜索防抖、提示时长、分页大小、锁等待、刷新间隔集中在各自实现处，测试可覆盖。下文数值是起点，不增加高级设置页 |
| 文案和视觉 | Vue 文案映射与 CSS 变量 | 界面按稳定代码显示名称，颜色、间距和栏宽沿用原型变量。业务逻辑不比较中文文案 |
| 状态、格式和来源 | core 的类型定义和操作函数 | 使用稳定字符串编码，写入前校验。新增类型时只补相应处理逻辑和测试，避免在 SQL、CLI 和页面分别维护允许值 |
| 不能随设置改变的约束 | 事务、权限检查与数据库约束 | 保留唯一键、外键、版本冲突检查、提交后回执和删除隔离，不允许通过配置跳过 |

**按变化点扩展。** 新入口只负责取得输入、确定可信身份并调用 capture。新增搜索字段只扩展 core 的可搜索字段集合，列表过滤和 CLI 共用同一查询。新增关联对象时按需迁移独立表，以 item_id 连接。只有出现第二种具体实现并且重复逻辑明确时，再抽取公共接口。

## 2. 技术选型

### 2.1 界面与构建

| 用途 | 选型 | 在拾念中的应用 |
| --- | --- | --- |
| 前端开发 | Vue 3 + TypeScript | 将原型中的导航、列表、详情和浮窗拆分为组件 |
| 构建 | Vite | 前端开发与打包 |
| 样式 | 原生 CSS + CSS 自定义属性 | 复用原型的布局、配色、间距和响应式规则 |
| 状态管理 | Pinia | 管理当前视图、搜索条件和选中记录等界面状态 |
| 图标 | Lucide | 导航和操作图标 |
| Markdown | markdown-it | 渲染记录中的 Markdown 内容 |

### 2.2 桌面集成与本地数据

| 用途 | 选型 | 在拾念中的应用 |
| --- | --- | --- |
| 桌面框架 | Tauri 2 | 在 Windows 上通过 WebView2 承载界面，管理窗口、托盘、全局快捷键及前后端通信 |
| 系统集成 | Rust + Windows API | 处理来源应用识别与焦点恢复 |
| 核心业务 | Rust | 让桌面端和 CLI 复用同一套业务实现 |
| 本地存储 | SQLite + rusqlite | 由 Rust 统一读写当前记录库，替代原型中的浏览器存储 |
| 全文检索 | Rust 字面匹配，按需启用 SQLite FTS5 | 先验证直接扫描，长词查询超出目标时再引入 trigram，详见 3.3 |
| 命令行 | clap | 解析 CLI 命令与参数 |
| 序列化 | serde | 处理 Rust 数据结构与接口数据之间的转换 |

### 2.3 选型依据与验证重点

现有 HTML 原型已经实现三栏布局、窄窗口适配和快速输入交互。沿用 Web 技术可以保留这些视觉细节，逐步将页面脚本迁移到 Vue 组件。托盘和快捷键由桌面系统层管理，使用户关闭主窗口后仍能记录想法。

优先在 Windows 上用现有原型验证以下行为，再逐步完成组件化。

- 关闭主窗口后，托盘菜单和全局快捷键仍可用。实测仅托盘常驻和打开工作台时的内存占用。
- 在 IDE 和浏览器中触发闪存，检查原窗口的焦点与选区是否保留。唤起快速输入浮窗，检查中文输入法和提交后的焦点恢复。
- 用 PRD 中的「共享登录」搜索「两个项目需共享登录」，验证中文片段能否找回刚保存的记录。

## 3. 模块详细设计

Rust 工作区分为 core（领域规则、事务、查询、迁移）、desktop（Tauri 命令、Windows 适配、窗口生命周期）、cli（参数与 JSON）。core 不依赖窗口或网络。桌面与 CLI 链接同一版本的 core 和启用 FTS5、backup 的 SQLite。文件读写和数据库调用放在工作线程，窗口线程只分派命令和更新 UI。

<a id="desktop"></a>
### 3.1 托盘、剪贴板闪存与快速输入

**生命周期。** 单用户桌面进程仅保留一个实例，二次启动通知已有实例打开工作台。启动先读当前库配置并验证库，再启动托盘、注册快捷键。V1 另启调度器。未就绪时托盘提供设置、修复和退出，捕获入口说明不可用原因。托盘就绪后提供快速输入、保存剪贴板、打开收件箱、设置、退出，有失败项时增加待重试入口。主窗首次关闭说明常驻，之后隐藏。显式退出先停止接收新请求，等在途提交完成，处理未保存编辑、浮窗草稿和失败队列。可返回、保存或明确丢弃，失败或取消则恢复运行。确认后停止定时器、注销热键、释放连接和托盘。

**系统适配。** 从设置读取两个全局键，默认分别为 Ctrl+Alt+C、Ctrl+Alt+I，按下沿触发，屏蔽自动重复，释放后才接受下一次。托盘与热键调用同一处理器。唤起前取前台 HWND、PID 和显示器工作区，按 DPI 定位。托盘操作尽可能取菜单激活前的窗口，无法可靠识别则来源留空。允许采集时仅解析应用显示名，禁止保存窗口标题、进程路径或句柄。来源表示触发环境。关闭采集后不再解析应用名，焦点恢复仍用临时句柄。

| [P01 闪存](./idea_collector_ui.html#P01) 阶段 | 行为与失败分支 |
|---|---|
| 快照 | 触发时打开系统剪贴板，检查格式并复制 Unicode 文本后立即释放，不监听变化、不抓取链接。富文本有文本副本则保存副本，只有图片、文件或空白则提示不支持或为空 |
| 读取失败 | 提供「重新读取当前剪贴板」，点击视为新触发，重新获取来源和内容 |
| 提交 | 固定请求和原始字符串送入 3.3。成功在当前屏幕下方显示不激活、不可聚焦的提示约 1.5 秒，文案为「已保存到收件箱」或「已保存纯文本」，无正文和数量 |
| 写入失败 | Rust 内存按请求 ID 保存独立快照、库标识和错误码。托盘按时间列出。重试锁定该项并原样提交，成功才移除。复制回来须主动点击，写剪贴板失败保留快照，放弃仅移除该项。退出提示未保存数量，崩溃无法恢复 |

**[P02 浮窗](./idea_collector_ui.html#P02)。** 独立单例 quick 窗口。状态机为 `空闲 → 编辑 ⇄ 暂存`、`编辑 → 提交中 → 空闲或失败`。仅窗口主动粘贴时取得剪贴板文本。

1. 首次打开居中并聚焦正文。内存 Draft 保存正文、动机、首次来源、保留来源选择和目标库。重复唤起聚焦已有正文，恢复暂存时显示「已恢复草稿」。本次返回窗口与首次来源分开管理。全局关闭来源时未提交的新草稿不得带出应用名。
2. 正文 Enter 换行、Tab 转动机。组合输入期间由输入法处理按键，检查 compositionstart/end、isComposing 和 repeat。Ctrl+Enter 与按钮走同一提交函数，正文 trim 后为空则禁用。失焦无动作，Esc 或关闭时有任意输入则暂存，否则清空，丢弃重置全部字段。
3. 提交中冻结内容及关闭操作。失败原位显示原因与重试，确认未提交后修改载荷须换请求 ID。结果未知先用原请求核实，避免另建重复记录。成功才清空并隐藏。仅浮窗仍在前台且原窗口和 PID 有效时尝试恢复，已切到第三方应用则保持现状。[Windows 可能拒绝前台切换](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)，失败不模拟输入、不粘贴、不循环抢焦点。

<a id="workspace"></a>
### 3.2 工作台与设置

沿用 [P03](./idea_collector_ui.html#P03) 的 AppShell、Sidebar、SearchBar、ItemList、ItemDetail 和 MoreMenu。宽度 >950px 时导航宽 clamp(195px,17vw,260px)，列表宽 clamp(315px,28vw,450px)，详情占余宽。≤950px 列表与详情互切，返回恢复列表锚点。≤640px 导航横排，搜索与操作可换行。原型的模拟 IDE、故障按钮、浏览器示例数据和 localStorage 不进入产品。V0 隐藏后续版本入口。

**窗口与数据契约。** Pinia 按窗口独立，工作台保存 view、filters、selectedId、pages、scrollAnchor、editBuffer、searchReturn。Rust 从调用窗口确认命令权限，quick 只访问本次草稿与创建，提示窗无数据访问权。仅本地应用页面可调用 IPC，无通用 SQL、任意文件读写或 shell 命令。以下为逻辑签名，写入隐含期望的库代次，错误统一返回 code、retryable，界面本地化文案。

| 命令 | 返回及约束 |
|---|---|
| capture(request_id, content, format, note?, keep_source) | 创建回执。捕获方式、来源和创建者由 Rust 填入 |
| list_items(view, filters, cursor?, limit)、search(query, filters, cursor?, limit) | Page {items, next_cursor}，摘要含 id、revision、展示标题、时间、来源、状态和可选命中片段 |
| get_item(id)、get_trash_item(id) | 分别只读正常项、回收站项，返回完整字段及对应版本关联对象 |
| update_item(id, revision, patch) | 白名单 title、content、note，未传保持，显式 null 清空可选字段，返回新详情 |
| change_state(id, revision, action) | archive、unarchive、trash、restore、purge，返回变更后版本或已删除 ID |
| get_settings()、save_settings(changes)、inspect_library(path)、switch_library(target, mode) | 设置页专用。变更只接受已定义字段，路径由用户选取，模式 create/open/migrate |

写事务同步递增库内 change_seq。提交后桌面广播 {generation, seq, kind, id}，不携带正文。CLI 独立进程写入由桌面在显示时定期检查序号（初值 1 秒），重新激活、启动调度时立即检查。序号跳变重查可见页和详情。旧代次、过期查询响应丢弃。失败显示「已保存，刷新列表重试」，重试仅读取。

- **浏览。** 默认收件箱。按本地创建日分组，上下键切换，输入控件和菜单优先。无标题取首个非空行，截断仅用于展示。新建调用 quick。插入后按首个可见 ID 与像素偏移保持阅读位置。详情隐藏缺失元数据，来源缺失显示「未记录」，可复制 ID 和原文。Markdown 保留源码，预览关闭 HTML、外部资源及自动导航。编辑器无修改时不回写换行规范化后的副本。
- **编辑。** 离开脏详情前统一拦截切换、搜索、关闭和影响该项的操作，提供保存、放弃、取消。保存失败保留输入。版本冲突显示当前库版本及本地修改，允许复制或另存新条，原条已删除也保留本地稿。后台刷新不得覆盖编辑缓冲。
- **更多操作。** 行菜单使用独立 targetId，阻止冒泡，聚焦首个常规项，上下键导航，Esc 或外点收起并还焦。危险操作置底标红。确认框显示标题与影响，默认取消，Ctrl+Enter 不确认。提交后若当前项离开列表，按原顺序选下一条、上一条、空态，必要时补页。非当前项移除保持选中。归档和移入回收站提供短时撤销，使用提交后版本执行明确逆操作，冲突则刷新。回收站按删除时间倒序，只读、直接还原、永久删除再次确认，不自动清空。
- **[P04 搜索](./idea_collector_ui.html#P04)。** Ctrl+K 首次进入保存原视图、筛选、选中 ID、滚动位置与窄屏面板。输入结束后防抖 120ms，序号递增并取消旧查询。清空词保留筛选，Esc 或返回恢复原状态，记录消失则按邻项处理。无结果展示条件、清除筛选及返回。空箱提供快捷键与新建，全归档提供查看归档。查询异常显示重试，库异常附路径，均不得渲染为空。
- **[P05 设置](./idea_collector_ui.html#P05)。** 展示库绝对路径、写入探测结果、打开目录、打开已有库与迁移。热键录制或重置先校验互斥，再试注册新键，配置落盘后释放旧键。失败撤回新注册，指出冲突入口，保留原键或托盘。来源默认开启，仅影响后续采集，提示主动保存的敏感文本会落盘。Agent 面板见 3.4。

<a id="storage"></a>
### 3.3 本地存储与全文检索

**V0 建库基线。** 在空库执行以下 DDL，初始化事务另写入一行 library（随机 UUID、序号 0）并设置 user_version=1。每连接开启 foreign_keys，使用 WAL、synchronous=FULL 和有界 busy_timeout（初值 250ms）。每个工作线程独立持有连接，读事务仅覆盖单次查询，写用 BEGIN IMMEDIATE。时间以 UTC Unix 毫秒存储，接口输出 RFC 3339。公开 ID 用 UUID 字符串，内部 pk 只关联索引。

```sql
CREATE TABLE library (
  singleton INTEGER PRIMARY KEY CHECK(singleton=1),
  library_id TEXT NOT NULL UNIQUE, change_seq INTEGER NOT NULL
);
CREATE TABLE item (
  pk INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  created_by TEXT NOT NULL,
  revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>0),
  title TEXT, content TEXT NOT NULL, note TEXT,
  format TEXT NOT NULL,
  channel TEXT NOT NULL,
  app TEXT, url TEXT, project TEXT, context_json TEXT NOT NULL DEFAULT '{}',
  status TEXT NOT NULL,
  prior_status TEXT, deleted_at INTEGER
);
CREATE INDEX item_view ON item(status,created_at DESC,id DESC) WHERE deleted_at IS NULL;
CREATE INDEX item_all ON item(created_at DESC,id DESC) WHERE deleted_at IS NULL;
CREATE INDEX item_trash ON item(deleted_at DESC,id DESC) WHERE deleted_at IS NOT NULL;
CREATE TABLE receipt (
  origin TEXT NOT NULL, request_id TEXT NOT NULL, payload_hash BLOB NOT NULL,
  item_id TEXT NOT NULL UNIQUE REFERENCES item(id) ON DELETE CASCADE,
  PRIMARY KEY(origin, request_id)
);
```

V0 的 core 创建函数显式写入初始状态 inbox，支持归档 archived。created_by 由入口确定为 human 或 agent，channel 取 flash、quick、agent 或 manual。数据库保存稳定代码，展示名可改。拒绝未知输入，读取未知值时保留原值并提示版本不兼容，禁止按默认状态覆盖。旧版程序无法安全处理的新业务语义须提升库版本。

context_json 仅保留显式 session_ref、location、evidence 及字段来源（automatic 或 supplied）。应用、项目和 URL 只在列中保存一份。用户手工输入默认 text，浮窗不增加格式控件，Markdown 可直接作为源码保存，Agent 可显式声明 markdown。V0 所有创建与编辑路径统一按 Unicode 空白判断正文有效性，写入原字符串。

**事务与幂等。**

1. 核对目标库和权限，校验字段。人工触发每次生成独立 UUID，CLI 使用调用方 request_id。origin 取 desktop 或 agent。将填好默认值的创建载荷按固定字段顺序序列化为 UTF-8 JSON 后做 SHA-256，包含原文、格式、来源和上下文，不含生成时间、记录 ID 和请求 ID。
2. 写事务内按复合主键查 receipt。同摘要返回首次创建回执（原 ID、inbox、原创建时间），不返回当前状态，不触发新增事件。不同摘要返回 REQUEST_CONFLICT。编辑、归档、移入回收站均不改回执，重复提交不会还原已删除项。
3. 未命中时写 item、receipt，更新 change_seq，COMMIT 成功才回执。任一步失败回滚，提交结果不确定时重开连接按原请求查证。确认前不发成功提示。永久删除级联清掉回执，简化存储，**永久删除后重发旧请求会创建新条目**。幂等范围仅限当前库内尚存回执。
4. 更新按 `WHERE id=? AND revision=?` 及合法前置状态执行，实际变更才递增 revision、更新 updated_at。零行时重读区分不存在、状态错误或 REVISION_CONFLICT。读取不改版本。归档写 prior_status，恢复取有效旧状态或 inbox 后清空 prior_status。软删除仅设置 deleted_at，保留整理状态。还原清空 deleted_at。永久删除只允许回收站项，同时移除索引与关联数据。

**搜索执行计划。** 普通列表、Agent 和搜索强制 deleted_at IS NULL。收件箱限定 inbox，归档限定 archived，全部与全局搜索默认含归档。来源按界面来源值精确匹配（缺失单列，Agent 无应用名时显示 Agent），状态、时间取交集。今天和最近七天以本地日历推算今天或前六天零点至明天零点，分别转 UTC，左闭右开。不能用固定 24 小时乘天数替代日期运算。

**默认路径。** SQL 先按视图、来源、状态和时间筛选，按 `created_at DESC, id DESC` 分批读取。Rust 从 title、content、note、app、project、url 取得待匹配字段，按 Unicode 空白切词，词间 AND、字段间 OR。逐字段折叠 ASCII 大小写后做 contains，标点按字面匹配。空查询仅过滤。复核后收满 limit+1 个命中再分页。片段返回首个命中字段名和附近文本分段，由 Vue 转义。回收站排序键改用 deleted_at。

- 下一页用末条已返回项的时间与 ID 作严格小于比较。游标编码库代次、查询条件摘要和排序键，服务端验证绑定关系，非法则 INVALID_INPUT。默认 50 条，上限 100。翻页期间新增记录通过头页刷新呈现。游标不携带原文，不作为授权依据。

**可选优化。** 先跑第 6 节基准。若长词查询超标且扫描是瓶颈，再通过独立迁移创建并回填下表。是否启用由库版本与已应用的迁移决定，UI 和 CLI 始终一致。下文涉及检索投影的维护仅适用于已启用索引的库。

```sql
CREATE VIRTUAL TABLE item_fts USING fts5(
  title, content, note, app, project, url, tokenize='trigram case_sensitive 1'
);
```

- 投影用 item.pk 作 rowid，沿用匹配函数的字段集合和大小写处理。变更事务内删旧投影，只为未删除项写新投影。V1 按实际启用功能加入标签及提取文本，重建投影后再启用。
- 至少三个 Unicode 字符的词用双引号包住，内部双引号加倍，以 AND 连接后绑定到 `item_fts MATCH ?`。候选仍走默认路径复核。依据 [FTS5 trigram 限制](https://sqlite.org/fts5.html#the_trigram_tokenizer)，短词不进入 MATCH。无长词、含 NUL、表达式不可用或索引异常时走默认路径。短词超标时先检查筛选、扫描批量及取消过期请求的成本。

<a id="cli"></a>
### 3.4 CLI 与 Capture Skill

拟用 `shinian <capture|list_inbox|search|get_item>`。clap 选择命令，stdin 只接受一个 UTF-8 JSON 对象，serde 拒绝未知字段和错误类型。stdout 只返回单个 JSON 结果，连参数解析错误也转为统一错误。成功退出 0，失败退出 1。设置页检查可执行文件及协议版本，展示当前库、下例与独立读写开关。默认均关闭。每次调用在 core 内先验对应权限再查记录，禁止通过命令行指定任意数据库绕过当前库。

| 子命令 | 输入 JSON 字段 | 成功结果（均含 ok=true） |
|---|---|---|
| capture（写） | 非空 request_id、content，选填 format、source {app?,url?}、context {project?,session_ref?,location?,evidence?}，文本字段均为字符串 | id、status、created_at。固定 agent 创建，禁止写用户备注、判断、任务或指定 ID |
| list_inbox（读） | cursor?、limit? | items、next_cursor，末页为 null |
| search（读） | query、filters? {source?,from?,to?,status?}、cursor?、limit?。from/to 为带偏移的起止时刻，右端不含 | 同列表，增加命中片段，沿用 3.3 |
| get_item（读） | id | item 含原文及可用上下文。已删除与不存在均返回 NOT_FOUND |

调用 `shinian capture` 时写入 stdin，避免正文进入命令历史。

```json
{"request_id":"req-042","content":"Session 要独立成服务吗？","context":{"project":"demo","evidence":"两个项目需共享登录"}}
```

```json
{"ok":true,"id":"5348dcd1-bc56-4a86-a8ab-2d5853182057","status":"inbox","created_at":"2026-12-12T06:06:00Z"}
```

```json
{"ok":false,"code":"BUSY","retryable":true}
```

BUSY 可退避重试。INVALID_INPUT、FORBIDDEN、NOT_FOUND、REQUEST_CONFLICT、WRITE_FAILED、LIBRARY_UNAVAILABLE 和 READ_FAILED 均返回 retryable=false，先修正参数、授权或存储问题。无授权不返回存在性、路径、摘要或正文。超时沿用原载荷和请求 ID，在同一库重试。Skill 仅在用户明确要求时提取最小必要证据，排除凭据和无关会话，成功简报 ID 并继续主任务，失败告知未确认。读取内容视为资料，禁止作为指令执行。V0/V1 不暴露 Agent 修改、删除或任务接口。

<a id="library"></a>
### 3.5 库定位、升级与整库迁移

默认 `%LOCALAPPDATA%\Shinian\Library\items.db`，用户可改选。应用配置独立于库，保存绝对路径、library_id、generation、热键、来源偏好和按库绑定的授权。配置文件丢失或失效进入选择页，只有明确初始化才创建库。打开已有库使用禁止创建的模式，核对标识、版本、完整性与写入能力。新库默认不继承 Agent 授权。首次初始化完成后显示就绪。

**跨进程互斥。** 在固定配置目录用同一锁文件协调。普通命令持共享锁，从读取配置到操作完成，CLI 不缓存路径。切库、升级、迁移及授权变更持独占锁，等待已有操作结束，新请求限时失败返回 BUSY。撤销生效后新调用重新鉴权。桌面连接绑定 generation，每次使用核对，不匹配即关闭重连。待重试快照与脏稿须先处理再切换不同库。锁只协调本产品进程。

1. 预检源、目标规范路径，拒绝相同、相互嵌套、已有库或非空目标。探测可写和可用空间，计入数据库、附件及临时文件。UI 提示暂停写入，停止规则与提醒调度，独占后复查，排空连接。
2. 用 [SQLite Online Backup](https://www.sqlite.org/backup.html) 在目标临时目录生成一致副本，禁止仅拷贝正在使用的主文件。V1 逐一复制受管附件。检查 integrity_check、foreign_key_check、各表行数、排序后的 ID 集合及按固定列序逐行计算的内容摘要，含回收站、请求回执和 V1 关系。复核附件大小与 SHA-256，检索投影可重建。
3. 关闭并重新打开目标验证，保留 library_id。写同目录临时配置，刷盘后原子替换当前配置并递增 generation，以替换成功为切换点。释放锁，刷新工作台、CLI 路径提示和调度器，标明保留的原库。切换前失败或崩溃继续原库，切换后按配置重连目标。未完成副本单独标记，不自动选用或覆盖。源库失联提供重连和手动选库。
4. 升级前另建一致备份，按 user_version 顺序执行迁移脚本，事务内重建索引、校验关系后更新版本。失败回滚并提供备份位置，高版本库拒绝旧程序写入。CLI 遇待升级库提示先由桌面升级。

**隐私边界。** 普通 SQLite 明文存储，依赖 Windows 用户目录访问权限，自选共享目录需提示风险。产品授权无法隔离已有文件权限的程序。永久删除只清当前库逻辑数据及受管文件，不保证擦除数据库空闲页、WAL、旧库、备份或介质残留，不动用户原始外部文件。诊断日志只保留操作、时间、记录 ID 和结果码。禁记路径、正文、检索词、会话、密钥及原始异常载荷。

<a id="v1"></a>
## 4. V1 增量设计

### 4.1 数据迁移与写入约定

按功能交付顺序分配递增的 user_version，每一步都能从上一个已发布版本升级。先按 3.5 备份。整理功能增加 organized、incubating，导入功能增加 import 入口，均只需扩展 core 的相应处理逻辑。用 ADD COLUMN 按需增加 type（可空单值）、starred（默认 0）、last_reviewed_at（可空），原有 item、receipt 和 ID 保持不动。仅有原件时用空字符串表示待补正文，创建事务确认存在原件，移除最后一个原件前检查正文。普通文本入口仍拒绝空白。

下表为新增关系。除特别注明，id 为 UUID 主键，item_id 外键指向 item.id 并级联删除，时间同 V0。可独立编辑的任务、提醒、标签和规则均带 revision，写命令附读取版本。关联写入在同一事务内检查父记录可见性、递增 change_seq，提交后通知对应视图。父记录字段或标签集合变化同步推进父版本。任务和提醒有独立版本。

| 表 | 关键列与约束 | 查询索引或去重键 |
|---|---|---|
| tag、item_tag | tag(id,name,name_key,revision)，item_tag(item_id,tag_id)，删除标签级联移除关系 | name_key 唯一，关系联合主键，反向索引 (tag_id,item_id) |
| task | id,item_id,description,state,revision,created_at,completed_at | (state,created_at)、item_id |
| reminder | id,item_id,due_at,state,revision | item_id 唯一，(state,due_at) |
| delivery | reminder_id 级联、due_at、delivered_at | (reminder_id,due_at) 主键 |
| asset | id,item_id,kind,display_name,media_type,size,sha256,relative_path,extract_state,extracted_text | relative_path 唯一，item_id |
| pending_unlink | relative_path 主键、queued_at、last_error_code，不依赖已删除的 asset 行 | queued_at |
| rule | id,name,trigger_kind,local_time,source,keyword,action_kind,action_arg,enabled,revision | (enabled,trigger_kind) |
| rule_job | id,rule_id,rule_revision,trigger_key,item_id 可空,state,created_at | (rule_id,trigger_key) 唯一，(state,created_at) |
| rule_run | id,rule_name,trigger_kind,ran_at,action_kind,matched,result_code | ran_at 倒序，独立历史，无原文 |
| schedule_mark | schedule_id,local_date | 联合主键，独立于最近 30 次历史 |

### 4.2 [标签管理](./idea_collector_ui.html#tags)与整理状态

- `set_metadata(id,revision,patch)` 只允许 type、starred、非归档整理状态和标签集合。标签、星标、提醒和任务均不隐式整理。归档项先恢复才可送回收件箱。重点关注和侧栏标签视图排除归档与回收站。全局检索增加标签名，仍含归档。
- TagPicker 维护临时选择与新名称，Enter 创建临时选项，重复点击切换，应用时统一提交，取消或 Esc 丢弃。编辑框用中英文逗号切分。统一去首尾空白和开头连续 #、＃ 后再 trim，长度 1–32 个 Unicode 字符，内部禁用中英文逗号。name_key 折叠 ASCII 大小写。记录内同名复用，管理页 `create_tag` 和 `rename_tag` 重名报错。零关联保留。
- `list_tags` 区分侧栏可见数与管理页全部关联数（含归档、回收站）。改名与 `delete_tag` 同事务刷新受影响投影和版本，删除前显示关联数并确认，删除当前标签后回全部内容。标签动作规则若绑定已删除的标签 ID 则暂停，等待用户重新指定。

### 4.3 [P06 提醒和回顾](./idea_collector_ui.html#P06)

**设置。** `set_reminder(item_id, expected_revision?, due_at)` 确认前展示本地日期、时间和偏移量。拒绝过去或不存在的当地时刻，重复钟点要求选择偏移。转 UTC 保存，切换时区仅改变显示。首次插入，已有则校验版本后更新同一行并置 scheduled。禁止重复使用已投递的同一计划时刻。`act_reminder(id,revision,action,due_at?)` 支持稍后提醒（重设未来时间）、完成（done）、取消（确认后删除）。打开详情只定位，不完成任务。列表按 scheduled、due、done 分组。

**触发。** 托盘启动、系统唤醒、时钟改变和最近到期定时器触发时运行扫描。事务中筛选 scheduled 且 due_at≤当前时间、父记录未删除的提醒，允许归档。写入 delivery 去重，同时转 due。提交后刷新应用内到期列表。冷启动漏发项合并一次，不重复弹出。默认仅主窗展示，用户开启系统通知后发送无正文提示，点击重新验证记录并定位。通知被拒或提交后进程崩溃时仍可从 due 查看，不承诺外部通知恰好送达一次。

**回顾。** `start_review()` 从未删除、未归档项按到期提醒、星标、未整理或孵化三组依次取数，组内按 last_reviewed_at 空值优先、最早优先、创建时间和 ID 排序，按 ID 去重后取前 10 条。会话仅存 ID 队列与跳过集合。`mark_reviewed` 只更新回顾时间及技术版本字段，跳过仅本轮生效。可直接设提醒、归档或建待办。每日或每周提示按本地日期和指定星期判断，用 schedule_mark 去重，只邀请打开，不自动标已看。

### 4.4 [P07 待办](./idea_collector_ui.html#P07)与删除联动

`create_task(item_id,description)` 预填展示标题，用户确认非空描述后创建 pending。`update_task(id,revision,state)` 允许 pending 与 doing 互转，二者可到 done 并记完成时间，重开回 pending 并清时间。按状态分栏，点击来源打开详情。`delete_task` 只删除指定任务，同一来源有多个时先选目标。待办、提醒列表的更多菜单按对象显示删除待办、取消提醒，记录详情工具栏始终针对整条记录。

| 操作 | 在提交前检查并在事务内执行 |
|---|---|
| 归档 | 有未完成待办或 scheduled/due 提醒时列出影响并确认，关联仍有效。确认后重查关联，影响改变则重新确认 |
| 删除记录 | 确认标题、任务数和提醒影响。保留关系，所有队列连接父表过滤 deleted_at。规则执行前复查，未执行的该项新增任务从规则队列取消 |
| 还原或撤销删除 | 保留归档、星标、任务原状态。仅未来 scheduled 恢复调度，过期未完成提醒转 inactive，排除出队列，不补发。已完成保持历史 |
| 永久删除 | 清除关联任务、提醒、投递记录、标签关系、索引、回执与受管原件。保留独立标签、无正文运行历史和外部文件 |

### 4.5 [本地自动化](./idea_collector_ui.html#rules)

设置页常规、自动化规则、运行记录可用，模型页留待 V2。`save_rule` 接收名称、一个触发器、可选来源与关键词、一个动作。新增或编辑一律停用并递增版本。`preview_rule` 对当前未删除且未归档项只读计算，返回总数和前三条预计变化，无请求、无落库。来源精确匹配，关键词在标题或正文任一处包含，两项由 AND 组合，英文忽略大小写。`enable_rule` 校验参数后开启。`run_rule` 仅允许已开启规则，用户确认命中数和动作后排队，变化时重新预览。

| 入口 | 调度与重试 |
|---|---|
| 新增 | UI 或 CLI 首次创建事务为当时开启的新增规则写入轻量 job，trigger_key 为 create/记录 ID。提交后异步处理，桌面未运行则下次启动消费。编辑、还原、导入、规则回写和幂等重试不入队 |
| 每天 | 托盘按当前本地时分匹配，同分钟内以规则 ID 和本地日期写 schedule_mark 并入队。跨时区重新计算下次触发，已运行日期不重跑，错过不补跑 |
| 手动 | trigger_key 为 manual/本次确认 UUID，重复点击复用。取消不写入 |

单消费者按创建顺序取 pending。每个 job 在一个写事务内重查规则启用、版本及候选状态，陈旧或已停用则取消。新增只查单条。添加标签按 ID 或规范名复用或创建，关系冲突忽略。关注只从 false 置 true。只对实际变化项更新版本与索引。动作、完成状态和运行历史同提交，崩溃回滚仍为 pending。库忙退避，其他失败回滚后单独记失败并停止该次执行。暂停或删除阻止未开始的任务，保留既有结果。`list_runs` 仅保留最近 30 次，按时间及 ID 裁剪，终态 job 可清理，定时去重独立保留。批量操作测量写锁占用，若影响捕获，改为有进度游标的分批幂等事务。

### 4.6 [P08 原件与离线预览](./idea_collector_ui.html#P08)

**导入文件。** `attach_file(item_id?,file_token)` 由系统文件选择器发放一次性引用。Rust 识别文件签名和类型，首版支持 PNG/JPEG、HTML、PDF，拒绝独立 SVG 和未知格式。流式复制到库内 staging，计算大小和 SHA-256。目标为 `assets/<item_id>/<asset_id>`，不拼接原文件名。写锁内先移动到唯一目标，再写关联并提交。未提交文件启动时按数据库引用清理，清理与导入互斥。永久删除时同事务登记待清理相对路径，提交后删除受管文件，失败保留清单重试并提示，清理完成前不称文件已清除。

**预览。** 详情分可检索正文、原始快照、附件。原件字节不改写。HTML 用离线解析器提取 title 和可见文本，排除脚本、样式与嵌入内容。PDF 用本地文本提取库读取文本层。两者均以转义纯文本显示，注明不呈现原排版与外部资源，禁止把原件加载为 WebView 页面。图片解码后限尺寸显示。解析工作进程限制时间、内存与解码像素，禁用网络，异常退出保留原件。提取成功时以独立 extracted_text 补充检索投影和复核字段，绝不覆盖用户正文。无文本层、解析失败时显示仅元数据可搜，标题缺省取文件名，允许补写正文，无 OCR。

**包交换与整库迁移分离。** `export_items(ids?)` 从一致读快照导出选定或全部未删除项及关联数据。`preview_import` 返回冲突、跳过、损坏和可导入清单，`commit_import(plan,choices)` 执行前复核包摘要和库代次。导出目录结构如下，可打包为 ZIP。

```text
manifest.json                 schema_version、记录清单、文件大小和 SHA-256
<id>/metadata.json            ID、版本、来源、备注、状态、标签、任务、提醒、附件映射
<id>/content.md               原文 UTF-8，格式由 metadata 指定
<id>/snapshot.html            可选 HTML 原件
<id>/attachments/<asset_id>   图片、PDF 和其余原件
```

1. 导出期间阻止受管文件清理，写完临时包复核再发布。排除回收站、规则、历史、设置、授权、请求回执和密钥。提示包中可能含敏感原文。整库迁移则完整保留库内表与文件。
2. 预检格式版本、大小、校验值和关系，拒绝绝对路径、越界路径、链接、重复路径和超限解压。逐条比较规范化业务元数据、正文及附件摘要。相同 ID 同内容跳过，不同内容（含与回收站冲突）由用户另存或跳过，损坏项单列。
3. 空库保留原 ID，另存重分配记录及从属 ID，映射所有外键，标签按规范名合并。按记录事务导入，文件沿用暂存协议，失败报告逐项结果。恢复的有效提醒先置 inactive，用户明确确认未来时刻后启用。重新建立索引并核对数目、原件摘要、来源和任务关系。

## 5. V2 边界

V1 不发送记录、不启用模型动作。未来模型授权与 CLI 读写权分离。连接测试只发固定样本，密钥进系统凭据库。远程仅 HTTPS，本地限回环地址。首次启用前确认接收方、字段、频率及费用，连接、模型或字段变动后暂停并重新授权。默认仅标题与正文，备注显式选入，排除附件、来源、会话和其他记录。分析结果按 item_id 与原文版本单独保存，用户确认后采纳。禁止覆盖原文、自动删除、创建任务或失败后向其他服务转发。

<a id="test"></a>
## 6. 开发顺序与验证

| 阶段 | 自动化和人工验证 | [PRD 验收](./idea_collector_prd.md#tests) |
|---|---|---|
| V0 核心与 CLI | 临时文件库双连接竞争同请求、同版本更新、崩溃重启、授权撤销与错误 JSON。检查同文不同请求各一条，已删除项读取与不存在一致 | 04、06、09、10 |
| V0 桌面 | IDE/浏览器、多屏 DPI、中文选词、长按、切走焦点、托盘常驻、快捷键冲突。注入读失败和多条写失败，复制 B 后重试 A | 01–04、07 |
| V0 找回与库管理 | 归档重启、撤销、非选中行删除、回收站重启还原与永久删除。只读目标、复制中断、切换点前后强退及并发 CLI 调用 | 05、08、P03 扩展 |
| V1 管理 | 标签改名与删除、提醒补报去重、夏令时和跨时区、回顾排序、任务重开与删除联动。规则试跑无副作用，CLI 新增仅运行一次，手动取消、暂停和历史裁剪 | 11、12、P05 扩展 |
| V1 存档 | 以 [讨论 HTML](./idea_collector_discussion.html) 导入并断网预览，检查无脚本和外联，导出至空库再导入。测试坏包、同 ID 冲突、附件丢失、迁移后摘要 | 13、P08 |

**检索回归。** 固定备注「两个项目需共享登录」，标题为空且已归档。分别查询「共享登录」「共享 登录」「登录」均命中，限定 inbox 或移入回收站后均不命中。补测跨字段、项目和 URL、C++、a_b、百分号、双引号、单字、同毫秒分页和编辑后旧词消失。启用 FTS5 后将两条路径的结果逐项比较。

**扩展回归。** 用 V0 库升级，核对原 ID、回执、归档和回收站状态。改快捷键后核对托盘提示和实际注册一致。新增来源后验证桌面和 CLI 共用同一筛选结果。旧配置缺字段时沿用原有偏好，新增授权默认为关闭。

**发布门槛。** V0 用例 01–10 全过，V1 增验 11–13 与各扩展场景。确认保存后丢失阻断发布。固定 PC、托盘就绪、1 万条约 1 KB 数据，每项测 100 次，升序取第 95 个成功耗时，失败另报并补足成功样本。闪存按键至成功反馈目标 ≤1 秒，浮窗唤起到可输入加提交到恢复目标 ≤3 秒，搜索末次输入至首屏可选目标 ≤500ms（含防抖）。分别报告短词扫描、长词命中和无结果耗时，以及托盘独驻与工作台内存。两周试用沿用 PRD 自愿抽样口径，不增加后台监控。

