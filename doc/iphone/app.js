// 拾念 · iPhone Edition 交互控制器
(function () {
  const seed = window.SHINIAN_IPHONE_DATA;
  const TYPES = ["想法", "日记", "资料", "Prompt", "代码", "模板"];
  const REUSABLE = ["Prompt", "代码", "模板"];

  const state = {
    theme: "light",
    frameless: false,
    tab: "today", // today | library | action | profile
    todaySeg: "recent", // recent | questions | suggestions
    libScope: "all", // all | inbox | starred | reuse
    libType: "",
    libProject: "",
    query: "",
    actionSeg: "tasks", // tasks | reminders | review
    reviewIdx: 0,
    clipVisible: true,
    syncState: "已同步 · 2分钟前",
    hasConflict: true,
    conflictChoice: "local",
    aiAutoSummary: true,
    barkPush: true,
    dailyReport: true,
    settingsPage: null, // null | 'backup' | 'llm' | 'reminder' | 'library'
    detailId: null,
    promptVars: {},
    thoughtKind: "延续",
    captureOpen: false,
    conflictOpen: false,
    draft: {
      content: "",
      type: "想法",
      project: "p-ios",
      starred: false,
      hasImage: false
    },
    items: JSON.parse(JSON.stringify(seed.items)),
    suggestions: JSON.parse(JSON.stringify(seed.suggestions)),
    tasks: JSON.parse(JSON.stringify(seed.tasks)),
    reminders: JSON.parse(JSON.stringify(seed.reminders)),
    cfg: JSON.parse(JSON.stringify(seed.settings)),
    projects: JSON.parse(JSON.stringify(seed.projects))
  };

  const $ = (id) => document.getElementById(id);

  function esc(str) {
    return String(str || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function highlight(text, q) {
    const safe = esc(text);
    const kw = (q || "").trim();
    if (!kw) return safe;
    const reg = new RegExp("(" + kw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + ")", "gi");
    return safe.replace(reg, '<mark class="hl">$1</mark>');
  }

  let islandTimer = null;
  function notifyIsland(msg) {
    const island = $("dynamicIsland");
    const label = $("islandText");
    if (!island || !label) return;
    label.textContent = msg;
    island.classList.add("expanded");
    clearTimeout(islandTimer);
    islandTimer = setTimeout(() => {
      island.classList.remove("expanded");
      label.textContent = "";
    }, 2200);
  }

  function extractTags(text) {
    const out = [];
    const seen = new Set();
    const re = /(?:^|\s)#([^\s#，,。！？!?:：]{1,24})/g;
    let m;
    while ((m = re.exec(text))) {
      const t = m[1].trim();
      if (t && !seen.has(t.toLowerCase())) {
        seen.add(t.toLowerCase());
        out.push(t);
      }
    }
    return out;
  }

  function extractPromptVars(text) {
    const out = [];
    const seen = new Set();
    const re = /\{\{\s*([^}]+?)\s*\}\}/g;
    let m;
    while ((m = re.exec(text))) {
      const k = m[1].trim();
      if (k && !seen.has(k)) {
        seen.add(k);
        out.push(k);
      }
    }
    return out;
  }

  function projectOf(id) {
    return state.projects.find((p) => p.id === id);
  }

  function renderCard(item, q) {
    const isReuse = REUSABLE.includes(item.type);
    const proj = projectOf(item.project);
    const cleanPreview = item.content.replace(/```[\s\S]*?```/g, "[代码片段]").replace(/\s+/g, " ").trim();
    const tagsHtml = (item.tags || [])
      .slice(0, 3)
      .map((t) => `<span class="tag-chip">#${highlight(t, q)}</span>`)
      .join("");
    return `
      <div class="item-card" data-open="${esc(item.id)}">
        <div class="item-top">
          <div class="item-title">${highlight(item.title, q)}</div>
          <button type="button" class="star-btn ${item.starred ? "on" : ""}" data-star="${esc(item.id)}" aria-label="重点关注">
            ${item.starred ? "★" : "☆"}
          </button>
        </div>
        <div class="item-preview">${highlight(cleanPreview, q)}</div>
        <div class="item-meta">
          <span class="type-pill ${isReuse ? "reusable" : ""}">${esc(item.type)}</span>
          ${item.question === "open" ? '<span class="tag-chip" style="color:var(--warn)">？待解问题</span>' : ""}
          ${proj ? `<span class="tag-chip"><span style="color:${proj.color}">●</span> ${esc(proj.name)}</span>` : ""}
          ${tagsHtml}
          <span class="meta-right">${esc(item.created_at)}</span>
        </div>
      </div>
    `;
  }

  function renderToday() {
    const openQuestions = state.items.filter((i) => i.question === "open");
    const picks = state.items.filter((i) => i.why).slice(0, 2);
    let listHtml = "";

    if (state.todaySeg === "recent") {
      listHtml = `<div class="card-stack">${state.items.map((it) => renderCard(it, "")).join("")}</div>`;
    } else if (state.todaySeg === "questions") {
      listHtml = openQuestions.length
        ? `<div class="card-stack">${openQuestions.map((it) => renderCard(it, "")).join("")}</div>`
        : `<div class="mapping-notes" style="text-align:center">暂无待解问题，点击任意记录详情可开启问题追踪。</div>`;
    } else {
      listHtml = state.suggestions.length
        ? `<div class="card-stack">${state.suggestions
            .map((s) => {
              const target = state.items.find((i) => i.id === s.itemId);
              return `
                <div class="suggest-card">
                  <div class="suggest-reason">✦ AI 整理建议</div>
                  <div style="font-size:14px;font-weight:650;margin-bottom:4px">${esc(target ? target.title : "")}</div>
                  <div style="font-size:12.5px;color:var(--m);line-height:1.45">${esc(s.reason)}</div>
                  <div class="suggest-actions">
                    <button type="button" class="btn-sm primary" data-accept-sug="${esc(s.id)}">${esc(s.actionLabel)}</button>
                    <button type="button" class="btn-sm ghost" data-ignore-sug="${esc(s.id)}">忽略</button>
                  </div>
                </div>
              `;
            })
            .join("")}</div>`
        : `<div class="mapping-notes" style="text-align:center">所有整理建议均已处理完毕。</div>`;
    }

    return `
      <div class="ios-nav-header">
        <div class="ios-title-group">
          <img src="${state.theme === "dark" ? "../../icons/icon.svg" : "../../icons/icon-light.svg"}" alt="拾念">
          <h1 class="ios-large-title">今日拾念</h1>
        </div>
        <button type="button" class="sync-pill" id="btnQuickSync">
          <span class="sync-dot ${state.hasConflict ? "warn" : ""}"></span>
          <span>${state.hasConflict ? "1 条同步分歧" : esc(state.syncState)}</span>
        </button>
      </div>

      ${
        state.clipVisible
          ? `
        <div class="clip-banner">
          <div class="clip-banner-body">
            <div class="clip-banner-title">📋 检测到剪贴板新内容 · 来源于 ${esc(seed.clipboardCandidate.source)}</div>
            <div class="clip-banner-text">${esc(seed.clipboardCandidate.text)}</div>
          </div>
          <button type="button" class="pill-primary" id="btnSaveClip">一键闪存</button>
          <button type="button" class="pill-ghost" id="btnDismissClip" aria-label="忽略">✕</button>
        </div>`
          : ""
      }

      <div class="section-head">
        <h2>今日焦点与到期回顾</h2>
        <button type="button" class="section-link" id="btnShufflePicks">换一组 ↻</button>
      </div>
      <div class="picks-grid">
        ${picks
          .map(
            (p) => `
          <button type="button" class="pick-card" data-open="${esc(p.id)}">
            <span class="pick-why ${p.question === "open" ? "warn" : ""}">${esc(p.why)}</span>
            <div class="pick-title">${esc(p.title)}</div>
            <div class="pick-sub">${esc(p.summary || p.content)}</div>
          </button>
        `
          )
          .join("")}
      </div>

      <div class="ios-seg">
        <button type="button" class="${state.todaySeg === "recent" ? "active" : ""}" data-today-seg="recent">最近记录</button>
        <button type="button" class="${state.todaySeg === "questions" ? "active" : ""}" data-today-seg="questions">
          待解问题 <span class="badge-count">${openQuestions.length}</span>
        </button>
        <button type="button" class="${state.todaySeg === "suggestions" ? "active" : ""}" data-today-seg="suggestions">
          整理建议 <span class="badge-count">${state.suggestions.length}</span>
        </button>
      </div>

      ${listHtml}
    `;
  }

  function renderLibrary() {
    const q = state.query.trim().toLowerCase();
    const filtered = state.items.filter((it) => {
      if (state.libScope === "inbox" && it.status !== "inbox") return false;
      if (state.libScope === "starred" && !it.starred) return false;
      if (state.libScope === "reuse" && !REUSABLE.includes(it.type)) return false;
      if (state.libType && it.type !== state.libType) return false;
      if (state.libProject && it.project !== state.libProject) return false;
      if (q) {
        const hay = [it.title, it.content, it.type, ...(it.tags || [])].join(" ").toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    const scopes = [
      ["all", "全部"],
      ["inbox", "收件箱"],
      ["starred", "重点关注"],
      ["reuse", "快速调用 (Prompt/代码)"]
    ];

    return `
      <div class="ios-nav-header">
        <h1 class="ios-large-title">文库与检索</h1>
        <span style="font-size:12.5px;color:var(--m)">共 ${filtered.length} 条</span>
      </div>

      <div class="ios-searchbar">
        <span style="color:var(--m)">🔍</span>
        <input id="searchInput" type="search" placeholder="搜索全文、#标签、代码或原件…" value="${esc(state.query)}">
        ${state.query ? '<button type="button" id="btnClearSearch" style="color:var(--m);font-size:13px">清除</button>' : ""}
      </div>

      <div class="chip-row">
        ${scopes
          .map(
            ([k, label]) =>
              `<button type="button" class="filter-chip ${state.libScope === k ? "active" : ""}" data-scope="${k}">${label}</button>`
          )
          .join("")}
      </div>

      <div class="chip-row" style="margin-bottom:10px">
        <button type="button" class="filter-chip ${state.libType === "" ? "active" : ""}" data-type="">全部分类</button>
        ${TYPES.map(
          (t) =>
            `<button type="button" class="filter-chip ${state.libType === t ? "active" : ""}" data-type="${t}">${t}</button>`
        ).join("")}
      </div>

      ${
        state.libProject
          ? `<div style="margin-bottom:10px;display:flex;align-items:center;justify-content:space-between;background:var(--accent-soft);padding:7px 12px;border-radius:10px;font-size:12.5px;color:var(--accent-ink)">
              <span>当前筛选项目：<b>${esc(projectOf(state.libProject)?.name || "")}</b></span>
              <button type="button" id="btnClearProj" style="color:var(--accent-ink);font-weight:600">查看全部 ✕</button>
            </div>`
          : ""
      }

      ${
        filtered.length
          ? `<div class="card-stack">${filtered.map((it) => renderCard(it, state.query)).join("")}</div>`
          : `<div class="mapping-notes" style="text-align:center;padding:28px 14px">未找到匹配记录，试试切换分类或清空搜索词。</div>`
      }
    `;
  }

  function renderAction() {
    const pendingCount = state.tasks.filter((t) => !t.done).length;
    const dueReminders = state.reminders.filter((r) => r.state === "due").length;
    const reviewQueue = state.items;
    const currentReview = reviewQueue[state.reviewIdx % reviewQueue.length];

    let bodyHtml = "";
    if (state.actionSeg === "tasks") {
      bodyHtml = `
        <form class="quick-task-bar" id="taskForm">
          <input id="newTaskInput" type="text" placeholder="直接新建待办（自动同步一条收件箱记录）…">
          <button type="submit" class="pill-primary" style="border-radius:12px;padding:0 14px">添加</button>
        </form>
        <div class="card-stack">
          ${state.tasks
            .map(
              (tk) => `
            <div class="task-row" data-toggle-task="${esc(tk.id)}">
              <button type="button" class="check-circle ${tk.done ? "done" : ""}">${tk.done ? "✓" : ""}</button>
              <div class="task-body">
                <div class="task-text ${tk.done ? "done" : ""}">${esc(tk.text)}</div>
                <div class="task-sub">
                  <span>⏰ ${esc(tk.due)}</span>
                  <span>· 关联：${esc(tk.itemTitle)}</span>
                  ${tk.bark ? '<span style="color:var(--accent)">· Bark推送</span>' : ""}
                </div>
              </div>
            </div>
          `
            )
            .join("")}
        </div>
      `;
    } else if (state.actionSeg === "reminders") {
      bodyHtml = `
        <div class="card-stack">
          ${state.reminders
            .map(
              (rm) => `
            <div class="item-card">
              <div class="item-top">
                <div class="item-title">${esc(rm.title)}</div>
                <span class="pick-why ${rm.state === "due" ? "warn" : ""}">${rm.state === "due" ? "已到期" : "已排期"}</span>
              </div>
              <div class="item-meta" style="margin-top:8px">
                <span>🔔 ${esc(rm.due)}</span>
                <span>· ${esc(rm.repeat)}</span>
                <span>· ${esc(rm.method)}</span>
              </div>
              <div class="suggest-actions">
                <button type="button" class="btn-sm primary" data-done-rem="${esc(rm.id)}">完成提醒</button>
                <button type="button" class="btn-sm ghost" data-snooze-rem="${esc(rm.id)}">+1小时稍后提醒</button>
                <button type="button" class="btn-sm ghost" data-open="${esc(rm.itemId)}">查看原文</button>
              </div>
            </div>
          `
            )
            .join("")}
        </div>
      `;
    } else {
      bodyHtml = `
        <div class="review-deck">
          <div class="review-progress">
            <span>周期回顾 · 本轮第 ${(state.reviewIdx % reviewQueue.length) + 1} / ${reviewQueue.length} 条</span>
            <button type="button" class="section-link" id="btnSkipReview">本轮跳过 →</button>
          </div>
          <span class="type-pill">${esc(currentReview.type)}</span>
          <h3 style="font-size:18px;margin:10px 0 8px">${esc(currentReview.title)}</h3>
          <p style="font-size:14px;line-height:1.6;color:var(--text-2);white-space:pre-wrap;margin:0">${esc(
            currentReview.content
          )}</p>
          <div style="margin-top:14px;font-size:12px;color:var(--m)">已读完？选择下次复习日期（已看并安排）：</div>
          <div class="review-schedule-grid">
            <button type="button" class="sched-btn" data-sched="3天后">3 天后</button>
            <button type="button" class="sched-btn" data-sched="7天后">1 周后</button>
            <button type="button" class="sched-btn" data-sched="30天后">1 个月后</button>
          </div>
        </div>
      `;
    }

    return `
      <div class="ios-nav-header">
        <h1 class="ios-large-title">行动与回顾</h1>
      </div>
      <div class="ios-seg">
        <button type="button" class="${state.actionSeg === "tasks" ? "active" : ""}" data-act-seg="tasks">
          待办 <span class="badge-count">${pendingCount}</span>
        </button>
        <button type="button" class="${state.actionSeg === "reminders" ? "active" : ""}" data-act-seg="reminders">
          提醒 <span class="badge-count">${dueReminders}</span>
        </button>
        <button type="button" class="${state.actionSeg === "review" ? "active" : ""}" data-act-seg="review">
          周期回顾
        </button>
      </div>
      ${bodyHtml}
    `;
  }

  function renderProfile() {
    const c = state.cfg;
    return `
      <div class="ios-nav-header">
        <h1 class="ios-large-title">设置与空间</h1>
      </div>

      <div class="panel-section-title">云端备份与多端同步（对齐桌面端设置）</div>
      <div class="ios-group">
        <div class="ios-row">
          <div>
            <div style="font-weight:600">云端加密同步 (${esc(c.backupPreset)})</div>
            <div class="ios-row-sub">${esc(c.backupBucket)} · ${esc(state.syncState)}</div>
          </div>
          <button type="button" class="pill-primary" id="btnRunSync">立即同步</button>
        </div>
        <button type="button" class="ios-row" data-open-settings="backup">
          <div>
            <div style="font-weight:500">☁ 云端备份配置与历史快照</div>
            <div class="ios-row-sub">S3 / OSS / R2 密钥、端到端加密口令、拉取与恢复</div>
          </div>
          <span style="color:var(--m)">配置 ›</span>
        </button>
        <button type="button" class="ios-row" id="btnOpenConflict">
          <div>
            <div style="font-weight:500">⇄ 同步分歧合并器</div>
            <div class="ios-row-sub">${state.hasConflict ? "发现 1 条双端编辑分歧，点击处理" : "当前无冲突，点击预览合并器"}</div>
          </div>
          <span style="color:${state.hasConflict ? "var(--warn)" : "var(--m)"};font-weight:600">
            ${state.hasConflict ? "1 待处理 ›" : "查看 ›"}
          </span>
        </button>
      </div>

      <div class="panel-section-title">核心设置（对齐桌面端 Settings 模块）</div>
      <div class="ios-group">
        <button type="button" class="ios-row" data-open-settings="llm">
          <div>
            <div style="font-weight:500">✦ LLM 大模型与自动整理</div>
            <div class="ios-row-sub">${esc(c.llmProvider)} · ${esc(c.llmModel)} · 自动摘要已${state.aiAutoSummary ? "开启" : "关闭"}</div>
          </div>
          <span style="color:var(--m)">配置 ›</span>
        </button>
        <button type="button" class="ios-row" data-open-settings="reminder">
          <div>
            <div style="font-weight:500">🔔 提醒、Bark 推送与 AI 报告计划</div>
            <div class="ios-row-sub">锁屏推送 · 周期回顾 · 日报/周报/月报定时生成</div>
          </div>
          <span style="color:var(--m)">配置 ›</span>
        </button>
        <button type="button" class="ios-row" data-open-settings="library">
          <div>
            <div style="font-weight:500">🗄 本地库与思维存档导入/导出</div>
            <div class="ios-row-sub">${esc(c.dbSize)}</div>
          </div>
          <span style="color:var(--m)">管理 ›</span>
        </button>
        <button type="button" class="ios-row" id="btnInAppTheme">
          <span>🎨 外观主题</span>
          <span style="color:var(--accent);font-weight:500">${state.theme === "dark" ? "深色模式" : "浅色模式"} ›</span>
        </button>
      </div>

      <div class="panel-section-title">项目集 (${state.projects.length})</div>
      <div class="ios-group">
        ${state.projects
          .map(
            (p) => `
          <button type="button" class="ios-row" data-jump-proj="${esc(p.id)}">
            <div>
              <div style="font-weight:600"><span class="project-dot" style="background:${p.color}"></span>${esc(p.name)}</div>
              <div class="ios-row-sub">${esc(p.summary)}</div>
            </div>
            <span style="font-size:12.5px;color:var(--m)">${p.count} 条 ›</span>
          </button>
        `
          )
          .join("")}
      </div>
    `;
  }

  function renderSettingsSubpage() {
    const c = state.cfg;
    const titles = {
      backup: "云端备份配置",
      llm: "LLM 大模型设置",
      reminder: "提醒与 AI 报告",
      library: "本地库与存档管理"
    };
    let body = "";
    if (state.settingsPage === "backup") {
      body = `
        <div class="panel-section-title">对象存储服务商（S3 兼容协议）</div>
        <div class="chip-row" style="margin-bottom:10px">
          ${["阿里云 OSS", "Cloudflare R2", "腾讯云 COS", "自定义 S3"]
            .map(
              (p) =>
                `<button type="button" class="filter-chip ${c.backupPreset === p ? "active" : ""}" data-set-oss="${p}">${p}</button>`
            )
            .join("")}
        </div>
        <div class="ios-group">
          <div class="ios-row"><span style="color:var(--m);width:84px">Endpoint</span><input data-cfg-input="backupEndpoint" value="${esc(c.backupEndpoint)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
          <div class="ios-row"><span style="color:var(--m);width:84px">Bucket</span><input data-cfg-input="backupBucket" value="${esc(c.backupBucket)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
          <div class="ios-row"><span style="color:var(--m);width:84px">目录前缀</span><input data-cfg-input="backupPrefix" value="${esc(c.backupPrefix)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
          <div class="ios-row"><span style="color:var(--m);width:84px">AccessKey</span><input data-cfg-input="backupAccessKey" value="${esc(c.backupAccessKey)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
          <div class="ios-row"><span style="color:var(--m);width:84px">端到端密码</span><input type="password" value="1234567890" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
        </div>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px;margin-bottom:16px">
          <button type="button" class="ctrl-btn" id="btnTestBackup">🔌 测试连通性</button>
          <button type="button" class="pill-primary" id="btnRunSync" style="border-radius:10px;padding:9px">☁ 立即上传备份</button>
        </div>
        <div class="panel-section-title">最近云端快照（支持跨端三方合并或恢复）</div>
        <div class="ios-group">
          <div class="ios-row">
            <div><div style="font-size:13.5px;font-weight:600">snap-20261230-2045 (Windows 桌面端)</div><div class="ios-row-sub">18.4 MB · 增量快照 · 数据库 v9</div></div>
            <button type="button" class="btn-sm primary" id="btnPullMerge">拉取合并</button>
          </div>
          <div class="ios-row">
            <div><div style="font-size:13.5px;font-weight:600">snap-20261230-1210 (iPhone 本机)</div><div class="ios-row-sub">18.1 MB · 自动定时备份</div></div>
            <span style="font-size:12px;color:var(--m)">已对齐</span>
          </div>
        </div>
      `;
    } else if (state.settingsPage === "llm") {
      body = `
        <div class="panel-section-title">模型服务商预设</div>
        <div class="chip-row" style="margin-bottom:10px">
          ${["DeepSeek", "OpenAI", "通义千问", "自定义兼容"]
            .map(
              (p) =>
                `<button type="button" class="filter-chip ${c.llmProvider === p ? "active" : ""}" data-set-llm="${p}">${p}</button>`
            )
            .join("")}
        </div>
        <div class="ios-group">
          <div class="ios-row"><span style="color:var(--m);width:84px">Base URL</span><input data-cfg-input="llmBaseUrl" value="${esc(c.llmBaseUrl)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
          <div class="ios-row"><span style="color:var(--m);width:84px">模型名称</span><input data-cfg-input="llmModel" value="${esc(c.llmModel)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
          <div class="ios-row"><span style="color:var(--m);width:84px">API Key</span><input data-cfg-input="llmApiKey" value="${esc(c.llmApiKey)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
        </div>
        <button type="button" class="ctrl-btn" id="btnTestLlm" style="width:100%;margin-bottom:16px;padding:10px">⚡ 发送测试请求验证模型</button>
        <div class="panel-section-title">AI 自动化能力开关</div>
        <div class="ios-group">
          <div class="ios-row">
            <div><div>新记录自动生成标题与要点摘要</div><div class="ios-row-sub">后台静默执行，不阻塞快速记录</div></div>
            <button type="button" class="ios-switch ${state.aiAutoSummary ? "on" : ""}" data-toggle-cfg="aiAutoSummary"></button>
          </div>
          <div class="ios-row">
            <div><div>日记夜间自动归纳当日小结</div><div class="ios-row-sub">汇总当天多段追加的日记片段</div></div>
            <button type="button" class="ios-switch on" data-toggle-cfg="dailyReport"></button>
          </div>
        </div>
      `;
    } else if (state.settingsPage === "reminder") {
      body = `
        <div class="panel-section-title">iOS 原生通知与 Bark 推送</div>
        <div class="ios-group">
          <div class="ios-row">
            <div><div>启用 Bark 远程锁屏推送</div><div class="ios-row-sub">桌面端或后台定时提醒同步推送到手机</div></div>
            <button type="button" class="ios-switch ${state.barkPush ? "on" : ""}" data-toggle-cfg="barkPush"></button>
          </div>
          <div class="ios-row"><span style="color:var(--m);width:84px">Bark 地址</span><input data-cfg-input="barkUrl" value="${esc(c.barkUrl)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:12.5px"></div>
          <div class="ios-row"><span style="color:var(--m);width:84px">推送分组</span><input data-cfg-input="barkGroup" value="${esc(c.barkGroup)}" style="flex:1;border:none;background:none;text-align:right;outline:none;font-size:13px"></div>
        </div>
        <button type="button" class="ctrl-btn" id="btnTestBark" style="width:100%;margin-bottom:16px;padding:10px">📲 发送一条测试推送到本机</button>
        <div class="panel-section-title">周期 AI 报告计划</div>
        <div class="ios-group">
          <div class="ios-row">
            <div><div>每日晚间拾念日报 (18:30)</div><div class="ios-row-sub">包含当日想法与已完成待办</div></div>
            <button type="button" class="ios-switch ${state.dailyReport ? "on" : ""}" data-toggle-cfg="dailyReport"></button>
          </div>
          <div class="ios-row">
            <div><div>每周五复盘周报 (17:30)</div><div class="ios-row-sub">自动保存为笔记并推送通知</div></div>
            <button type="button" class="ios-switch on"></button>
          </div>
        </div>
      `;
    } else {
      body = `
        <div class="panel-section-title">当前 SQLite 本地库状态</div>
        <div class="ios-group">
          <div class="ios-row"><div><div style="font-weight:600">沙盒路径</div><div class="ios-row-sub">${esc(c.libraryPath)}</div></div></div>
          <div class="ios-row"><span>数据体积</span><span style="color:var(--m);font-size:13px">${esc(c.dbSize)}</span></div>
          <div class="ios-row"><span>数据库 Schema 版本</span><span style="color:var(--ok);font-weight:600">v9 (与桌面端兼容)</span></div>
        </div>
        <div class="panel-section-title">思维存档包（manifest.json 标准包）</div>
        <div class="ios-group">
          <button type="button" class="ios-row" id="btnExportArchive">
            <div><div style="font-weight:500">📤 导出全库思维存档包</div><div class="ios-row-sub">通过 iOS 系统分享面板保存到「文件」或 AirDrop</div></div>
            <span style="color:var(--accent)">导出 ›</span>
          </button>
          <button type="button" class="ios-row" id="btnImportArchive">
            <div><div style="font-weight:500">📥 从「文件」导入存档或 PDF/图片原件</div><div class="ios-row-sub">冲突默认跳过，支持离线全文提取</div></div>
            <span style="color:var(--accent)">选择 ›</span>
          </button>
        </div>
      `;
    }

    $("detailContainer").innerHTML = `
      <div class="detail-topbar">
        <button type="button" class="back-btn" id="btnCloseSettingsSub">‹ 设置</button>
        <span style="font-size:15px;font-weight:700">${titles[state.settingsPage] || "设置"}</span>
        <button type="button" style="color:var(--accent);font-size:14px;font-weight:600" id="btnSaveSettingsSub">保存</button>
      </div>
      <div class="detail-scroll">${body}</div>
    `;
  }

  function renderDetail() {
    const page = $("detailPage");
    if (state.settingsPage) {
      page.classList.add("open");
      renderSettingsSubpage();
      return;
    }
    if (!state.detailId) {
      page.classList.remove("open");
      return;
    }
    const item = state.items.find((i) => i.id === state.detailId);
    if (!item) {
      state.detailId = null;
      page.classList.remove("open");
      return;
    }
    page.classList.add("open");

    const vars = extractPromptVars(item.content);
    const proj = projectOf(item.project);
    const related = state.items.filter((i) => i.id !== item.id && (i.project === item.project || i.type === item.type)).slice(0, 2);

    // 渲染代码块友好展示
    const formattedBody = esc(item.content).replace(
      /```([a-zA-Z]*)\n([\s\S]*?)```/g,
      '<div class="detail-code">$2</div>'
    );

    $("detailContainer").innerHTML = `
      <div class="detail-topbar">
        <button type="button" class="back-btn" id="btnCloseDetail">‹ 返回</button>
        <div style="display:flex;align-items:center;gap:12px">
          <button type="button" class="star-btn ${item.starred ? "on" : ""}" data-star="${esc(item.id)}" style="font-size:19px">
            ${item.starred ? "★" : "☆"}
          </button>
          <button type="button" class="btn-sm ghost" id="btnToggleQuestion">
            ${item.question === "open" ? "✓ 标记已解" : "？追踪问题"}
          </button>
        </div>
      </div>
      <div class="detail-scroll">
        <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
          <span class="type-pill ${REUSABLE.includes(item.type) ? "reusable" : ""}">${esc(item.type)}</span>
          ${proj ? `<span class="tag-chip"><span style="color:${proj.color}">●</span> ${esc(proj.name)}</span>` : ""}
          <span style="font-size:12px;color:var(--m);margin-left:auto">${esc(item.created_at)} · ${esc(item.source || "本机")}</span>
        </div>

        <h1 class="detail-title">${esc(item.title)}</h1>

        ${
          item.summary
            ? `<div class="ai-summary-box"><b style="color:var(--accent-ink)">✦ AI 要点：</b>${esc(item.summary)}</div>`
            : ""
        }

        ${
          vars.length
            ? `
          <div class="prompt-runner">
            <div style="display:flex;align-items:center;justify-content:space-between">
              <span style="font-size:12.5px;font-weight:700;color:var(--accent-ink)">⚡ 快速调用变量填充</span>
              <span style="font-size:11px;color:var(--m)">已调用 ${item.uses || 1} 次</span>
            </div>
            ${vars
              .map(
                (v) => `
              <div class="var-field">
                <label>{{${esc(v)}}}</label>
                <input type="text" data-var-input="${esc(v)}" placeholder="填写 ${esc(v)}（留空保留占位符）" value="${esc(
                  state.promptVars[v] || ""
                )}">
              </div>
            `
              )
              .join("")}
            <button type="button" class="pill-primary" id="btnCopyPrompt" style="width:100%;margin-top:10px;padding:9px;border-radius:10px">
              填充变量并复制全文
            </button>
          </div>
        `
            : ""
        }

        <div class="detail-content">${formattedBody}</div>

        <div style="display:flex;gap:6px;flex-wrap:wrap;margin-top:14px">
          ${(item.tags || []).map((t) => `<span class="tag-chip">#${esc(t)}</span>`).join("")}
          ${(item.assets || []).map((a) => `<span class="tag-chip">📎 ${esc(a)}</span>`).join("")}
        </div>

        <div class="thoughts-box">
          <div class="section-head" style="margin-bottom:10px">
            <h2>继续思考时间线 (${(item.thoughts || []).length})</h2>
          </div>
          ${
            (item.thoughts || []).length
              ? item.thoughts
                  .map(
                    (th) => `
                <div class="thought-item">
                  <div style="display:flex;align-items:center;gap:8px;margin-bottom:3px">
                    <span class="thought-kind">${esc(th.kind)}</span>
                    <span style="font-size:11px;color:var(--m)">${esc(th.at)}</span>
                  </div>
                  <div style="font-size:13.5px;line-height:1.5;color:var(--text-2)">${esc(th.text)}</div>
                </div>
              `
                  )
                  .join("")
              : `<div style="font-size:12.5px;color:var(--m);margin-bottom:8px">还没有追加思考，记录后续的证据、反例或结论吧。</div>`
          }

          <div class="thought-composer">
            <div style="display:flex;gap:6px;margin-bottom:6px">
              ${["延续", "证据", "反例", "结论"]
                .map(
                  (k) =>
                    `<button type="button" class="btn-sm ${
                      state.thoughtKind === k ? "primary" : "ghost"
                    }" style="padding:3px 9px;font-size:11.5px" data-th-kind="${k}">${k}</button>`
                )
                .join("")}
            </div>
            <textarea id="thoughtInput" placeholder="输入新的${esc(state.thoughtKind)}思考…"></textarea>
            <div style="display:flex;justify-content:flex-end">
              <button type="button" class="pill-primary" id="btnAddThought">追加到时间线</button>
            </div>
          </div>
        </div>

        ${
          related.length
            ? `
          <div class="thoughts-box">
            <div class="section-head"><h2>关联记录推荐</h2></div>
            <div class="card-stack">
              ${related.map((r) => renderCard(r, "")).join("")}
            </div>
          </div>
        `
            : ""
        }
      </div>
    `;
  }

  function renderCaptureSheet() {
    const backdrop = $("sheetBackdrop");
    const capSheet = $("captureSheet");
    const confSheet = $("conflictSheet");

    backdrop.classList.toggle("open", state.captureOpen || state.conflictOpen);
    capSheet.classList.toggle("open", state.captureOpen);
    confSheet.classList.toggle("open", state.conflictOpen);

    if (state.captureOpen) {
      const detectedTags = extractTags(state.draft.content);
      $("captureBody").innerHTML = `
        <div class="sheet-grabber"></div>
        <div class="sheet-header">
          <button type="button" style="color:var(--m);font-size:14px" id="btnCancelCapture">暂存收起</button>
          <span style="font-size:15px;font-weight:700">快速记录</span>
          <button type="button" class="pill-primary" id="btnSaveCapture">保存</button>
        </div>

        <div class="chip-row" style="margin-bottom:8px">
          ${TYPES.map(
            (t) =>
              `<button type="button" class="filter-chip ${state.draft.type === t ? "active" : ""}" data-draft-type="${t}">${t}</button>`
          ).join("")}
        </div>

        <textarea id="captureInput" class="capture-textarea" placeholder="随时记下闪念、代码或摘录，支持输入 #标签 自动归类…">${esc(
          state.draft.content
        )}</textarea>

        ${
          state.draft.type === "日记"
            ? `<div class="journal-hint">📖 今日日记已存在，保存后将按时间戳自动追加到《2026-12-30 日记》末尾</div>`
            : ""
        }

        ${
          state.draft.hasImage
            ? `<div class="journal-hint" style="display:flex;justify-content:space-between;align-items:center">
                <span>🖼 已附带屏幕截图 (PNG 原件 · 自动离线保存)</span>
                <button type="button" id="btnRemoveImg" style="color:var(--danger)">移除</button>
              </div>`
            : ""
        }

        <div id="detectedTagsBar" style="display:flex;gap:6px;flex-wrap:wrap;margin-top:8px;min-height:20px">
          ${
            detectedTags.length
              ? detectedTags.map((t) => `<span class="tag-chip" style="color:var(--accent-ink)">#${esc(t)}</span>`).join("")
              : '<span style="font-size:11.5px;color:var(--m)">草稿停止输入 300ms 自动本地加密暂存</span>'
          }
        </div>

        <div style="display:flex;align-items:center;justify-content:space-between;margin-top:12px;padding-top:10px;border-top:1px solid var(--line)">
          <div style="display:flex;gap:8px">
            <button type="button" class="btn-sm ghost" id="btnInsertHash"># 标签</button>
            <button type="button" class="btn-sm ghost" id="btnAttachMockImg">🖼 图片</button>
            <button type="button" class="btn-sm ${state.draft.starred ? "primary" : "ghost"}" id="btnDraftStar">
              ${state.draft.starred ? "★ 重点关注" : "☆ 关注"}
            </button>
          </div>
          <select id="draftProjectSelect" style="background:var(--bg-grouped);border:1px solid var(--line);border-radius:8px;padding:5px 8px;font-size:12px">
            <option value="">不归属项目</option>
            ${state.projects
              .map(
                (p) =>
                  `<option value="${esc(p.id)}" ${state.draft.project === p.id ? "selected" : ""}>${esc(p.name)}</option>`
              )
              .join("")}
          </select>
        </div>
      `;
    }

    if (state.conflictOpen) {
      const c = seed.conflictDemo;
      $("conflictBody").innerHTML = `
        <div class="sheet-grabber"></div>
        <div class="sheet-header">
          <button type="button" style="color:var(--m);font-size:14px" id="btnCloseConflict">关闭</button>
          <span style="font-size:15px;font-weight:700">同步分歧合并</span>
          <button type="button" class="pill-primary" id="btnResolveConflict">保存合并</button>
        </div>
        <div style="font-size:16px;font-weight:700;margin-bottom:4px">${esc(c.title)}</div>
        <div style="font-size:12px;color:var(--m);margin-bottom:12px">共同原文：${esc(c.base)}</div>

        <button type="button" class="conflict-side ${state.conflictChoice === "local" ? "chosen" : ""}" data-conf-pick="local">
          <div style="font-size:11.5px;font-weight:600;color:var(--accent-ink);margin-bottom:3px">采用本机版本（iPhone）</div>
          <div style="font-size:13.5px">${esc(c.local)}</div>
        </button>

        <button type="button" class="conflict-side ${state.conflictChoice === "remote" ? "chosen" : ""}" data-conf-pick="remote">
          <div style="font-size:11.5px;font-weight:600;color:var(--m);margin-bottom:3px">采用云端版本（Windows 桌面端）</div>
          <div style="font-size:13.5px">${esc(c.remote)}</div>
        </button>

        <button type="button" class="conflict-side ${state.conflictChoice === "both" ? "chosen" : ""}" data-conf-pick="both">
          <div style="font-size:11.5px;font-weight:600;color:var(--m);margin-bottom:3px">两行都保留</div>
          <div style="font-size:12.5px;color:var(--text-2)">同时保留两端修改并生成新版本历史</div>
        </button>
      `;
    }
  }

  function render() {
    document.documentElement.setAttribute("data-theme", state.theme);
    $("workbench").classList.toggle("frameless", state.frameless);
    $("showcaseLogo").src = state.theme === "dark" ? "../../icons/icon.svg" : "../../icons/icon-light.svg";
    $("btnThemeLabel").textContent = state.theme === "dark" ? "☀ 浅色模式" : "🌙 深色模式";
    $("btnFrameLabel").textContent = state.frameless ? "📱 显示边框" : "🔲 紧凑无框";

    const viewport = $("tabViewport");
    if (state.tab === "today") viewport.innerHTML = renderToday();
    else if (state.tab === "library") viewport.innerHTML = renderLibrary();
    else if (state.tab === "action") viewport.innerHTML = renderAction();
    else viewport.innerHTML = renderProfile();

    document.querySelectorAll(".tab-item").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.tab === state.tab);
    });

    renderDetail();
    renderCaptureSheet();
  }

  // 事件委托：覆盖所有动态交互
  document.addEventListener("click", (e) => {
    const t = e.target;

    // 星标切换
    const starBtn = t.closest("[data-star]");
    if (starBtn) {
      e.stopPropagation();
      const it = state.items.find((i) => i.id === starBtn.dataset.star);
      if (it) {
        it.starred = !it.starred;
        notifyIsland(it.starred ? "★ 已加入重点关注" : "已取消重点关注");
        render();
      }
      return;
    }

    // 打开记录详情
    const openCard = t.closest("[data-open]");
    if (openCard) {
      state.detailId = openCard.dataset.open;
      state.promptVars = {};
      render();
      return;
    }

    // 底部 Tab 切换
    const tabBtn = t.closest("[data-tab]");
    if (tabBtn) {
      state.tab = tabBtn.dataset.tab;
      state.detailId = null;
      state.settingsPage = null;
      render();
      return;
    }

    // 打开/关闭设置二级页及设置内操作
    const openSet = t.closest("[data-open-settings]");
    if (openSet) {
      state.settingsPage = openSet.dataset.openSettings;
      render();
      return;
    }
    if (t.id === "btnCloseSettingsSub" || t.id === "btnSaveSettingsSub") {
      if (t.id === "btnSaveSettingsSub") notifyIsland("✓ 设置已加密保存到本地");
      state.settingsPage = null;
      render();
      return;
    }
    const ossPresetBtn = t.closest("[data-set-oss]");
    if (ossPresetBtn) {
      state.cfg.backupPreset = ossPresetBtn.dataset.setOss;
      render();
      return;
    }
    const llmPresetBtn = t.closest("[data-set-llm]");
    if (llmPresetBtn) {
      state.cfg.llmProvider = llmPresetBtn.dataset.setLlm;
      render();
      return;
    }
    if (t.id === "btnTestBackup") {
      notifyIsland("✓ OSS 存储桶读写校验通过 (42ms)");
      return;
    }
    if (t.id === "btnPullMerge") {
      notifyIsland("☁ 已拉取最新增量，无新增冲突");
      return;
    }
    if (t.id === "btnTestLlm") {
      notifyIsland(`✓ ${state.cfg.llmModel} 响应正常 (186ms)`);
      return;
    }
    if (t.id === "btnTestBark") {
      notifyIsland("📲 Bark 测试推送已发出");
      return;
    }
    if (t.id === "btnExportArchive" || t.id === "btnImportArchive") {
      notifyIsland("已唤起 iOS 系统文件面板");
      return;
    }

    // 中央「+」快速捕获按钮
    if (t.closest("#btnFabCapture")) {
      state.captureOpen = true;
      state.conflictOpen = false;
      render();
      setTimeout(() => $("captureInput")?.focus(), 80);
      return;
    }

    // 遮罩点击收起
    if (t.id === "sheetBackdrop" || t.id === "btnCancelCapture" || t.id === "btnCloseConflict") {
      if (state.captureOpen && state.draft.content.trim()) {
        notifyIsland("草稿已自动暂存");
      }
      state.captureOpen = false;
      state.conflictOpen = false;
      render();
      return;
    }

    // 今日拾念分段切换
    const todaySeg = t.closest("[data-today-seg]");
    if (todaySeg) {
      state.todaySeg = todaySeg.dataset.todaySeg;
      render();
      return;
    }

    // 剪贴板一键闪存
    if (t.id === "btnSaveClip") {
      const tags = extractTags(seed.clipboardCandidate.text);
      state.items.unshift({
        id: "it-clip-" + Date.now(),
        title: "SQLite WAL 模式在 iOS 沙盒挂起前的 checkpoint 策略",
        content: seed.clipboardCandidate.text,
        type: "资料",
        status: "inbox",
        starred: false,
        question: "none",
        project: "p-ios",
        tags: tags.length ? tags : ["iOS架构"],
        source: seed.clipboardCandidate.source,
        created_at: "刚刚",
        summary: "来自系统剪贴板闪存：记录 iOS 后台挂起前释放 SQLite WAL 锁的注意事项。",
        thoughts: []
      });
      state.clipVisible = false;
      notifyIsland("✓ 剪贴板已闪存入库");
      render();
      return;
    }

    if (t.id === "btnDismissClip") {
      state.clipVisible = false;
      render();
      return;
    }

    if (t.id === "btnShufflePicks") {
      state.items.push(state.items.shift());
      notifyIsland("已刷新今日推荐组合");
      render();
      return;
    }

    if (t.closest("#btnQuickSync")) {
      if (state.hasConflict) {
        state.conflictOpen = true;
        render();
      } else {
        notifyIsland("☁ 云端库已是最新");
      }
      return;
    }

    // AI 整理建议处理
    const accSug = t.closest("[data-accept-sug]");
    if (accSug) {
      state.suggestions = state.suggestions.filter((s) => s.id !== accSug.dataset.acceptSug);
      notifyIsland("✦ 已采纳整理建议");
      render();
      return;
    }
    const ignSug = t.closest("[data-ignore-sug]");
    if (ignSug) {
      state.suggestions = state.suggestions.filter((s) => s.id !== ignSug.dataset.ignoreSug);
      render();
      return;
    }

    // 文库范围与分类筛选
    const scopeBtn = t.closest("[data-scope]");
    if (scopeBtn) {
      state.libScope = scopeBtn.dataset.scope;
      render();
      return;
    }
    const typeBtn = t.closest("[data-type]");
    if (typeBtn) {
      state.libType = typeBtn.dataset.type;
      render();
      return;
    }
    if (t.id === "btnClearSearch") {
      state.query = "";
      render();
      return;
    }
    if (t.id === "btnClearProj") {
      state.libProject = "";
      render();
      return;
    }

    // 行动页分段与待办/提醒/回顾操作
    const actSeg = t.closest("[data-act-seg]");
    if (actSeg) {
      state.actionSeg = actSeg.dataset.actSeg;
      render();
      return;
    }
    const taskRow = t.closest("[data-toggle-task]");
    if (taskRow) {
      const tk = state.tasks.find((x) => x.id === taskRow.dataset.toggleTask);
      if (tk) {
        tk.done = !tk.done;
        notifyIsland(tk.done ? "✓ 待办已完成" : "已重开待办");
        render();
      }
      return;
    }
    const doneRem = t.closest("[data-done-rem]");
    if (doneRem) {
      state.reminders = state.reminders.filter((r) => r.id !== doneRem.dataset.doneRem);
      notifyIsland("✓ 提醒已完成");
      render();
      return;
    }
    const snoozeRem = t.closest("[data-snooze-rem]");
    if (snoozeRem) {
      const rm = state.reminders.find((r) => r.id === snoozeRem.dataset.snoozeRem);
      if (rm) {
        rm.state = "upcoming";
        rm.due = "1 小时后提醒";
        notifyIsland("⏰ 已推迟 1 小时提醒");
        render();
      }
      return;
    }
    if (t.id === "btnSkipReview") {
      state.reviewIdx += 1;
      render();
      return;
    }
    const schedBtn = t.closest("[data-sched]");
    if (schedBtn) {
      state.reviewIdx += 1;
      notifyIsland(`已安排 ${schedBtn.dataset.sched}再次回顾`);
      render();
      return;
    }

    // 我的/同步页交互
    if (t.id === "btnRunSync") {
      state.syncState = "刚刚同步完成";
      notifyIsland("☁ 云备份增量同步成功");
      render();
      return;
    }
    if (t.closest("#btnOpenConflict")) {
      state.conflictOpen = true;
      render();
      return;
    }
    const jumpProj = t.closest("[data-jump-proj]");
    if (jumpProj) {
      state.libProject = jumpProj.dataset.jumpProj;
      state.tab = "library";
      render();
      return;
    }
    const cfgSwitch = t.closest("[data-toggle-cfg]");
    if (cfgSwitch) {
      const key = cfgSwitch.dataset.toggleCfg;
      state[key] = !state[key];
      render();
      return;
    }
    if (t.closest("#btnInAppTheme") || t.closest("#btnToggleTheme")) {
      state.theme = state.theme === "dark" ? "light" : "dark";
      render();
      return;
    }
    if (t.closest("#btnToggleFrame")) {
      state.frameless = !state.frameless;
      render();
      return;
    }

    // 详情页返回、问题追踪、Prompt复制、追加思考
    if (t.id === "btnCloseDetail") {
      state.detailId = null;
      render();
      return;
    }
    if (t.id === "btnToggleQuestion") {
      const item = state.items.find((i) => i.id === state.detailId);
      if (item) {
        item.question = item.question === "open" ? "resolved" : "open";
        notifyIsland(item.question === "open" ? "？已加入待解问题追踪" : "✓ 问题已标记解决");
        render();
      }
      return;
    }
    if (t.id === "btnCopyPrompt") {
      const item = state.items.find((i) => i.id === state.detailId);
      if (item) {
        let out = item.content;
        Object.entries(state.promptVars).forEach(([k, val]) => {
          if (val && val.trim()) {
            out = out.replace(new RegExp("\\{\\{\\s*" + k.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*\\}\\}", "g"), val.trim());
          }
        });
        item.uses = (item.uses || 0) + 1;
        if (navigator.clipboard?.writeText) {
          navigator.clipboard.writeText(out).catch(() => {});
        }
        notifyIsland("⚡ 已填充变量并复制到剪贴板");
        render();
      }
      return;
    }
    const thKindBtn = t.closest("[data-th-kind]");
    if (thKindBtn) {
      state.thoughtKind = thKindBtn.dataset.thKind;
      render();
      return;
    }
    if (t.id === "btnAddThought") {
      const box = $("thoughtInput");
      const val = (box?.value || "").trim();
      const item = state.items.find((i) => i.id === state.detailId);
      if (!val || !item) return;
      item.thoughts = item.thoughts || [];
      item.thoughts.push({ kind: state.thoughtKind, at: "刚刚", text: val });
      notifyIsland(`已追加「${state.thoughtKind}」思考`);
      render();
      return;
    }

    // 快速捕获抽屉交互
    const draftTypeBtn = t.closest("[data-draft-type]");
    if (draftTypeBtn) {
      state.draft.type = draftTypeBtn.dataset.draftType;
      render();
      return;
    }
    if (t.id === "btnInsertHash") {
      const inp = $("captureInput");
      if (inp) {
        state.draft.content = (inp.value ? inp.value + " #" : "#");
        render();
        const nextInp = $("captureInput");
        if (nextInp) {
          nextInp.focus();
          nextInp.setSelectionRange(nextInp.value.length, nextInp.value.length);
        }
      }
      return;
    }
    if (t.id === "btnAttachMockImg") {
      state.draft.hasImage = true;
      render();
      return;
    }
    if (t.id === "btnRemoveImg") {
      state.draft.hasImage = false;
      render();
      return;
    }
    if (t.id === "btnDraftStar") {
      state.draft.starred = !state.draft.starred;
      render();
      return;
    }
    if (t.id === "btnSaveCapture") {
      const raw = (state.draft.content || "").trim();
      if (!raw && !state.draft.hasImage) {
        notifyIsland("请输入内容或添加图片");
        return;
      }
      if (state.draft.type === "日记") {
        const journal = state.items.find((i) => i.type === "日记");
        if (journal) {
          const nowTime = new Date().toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
          journal.content += `\n\n${nowTime} ${raw}`;
          journal.created_at = "刚刚更新";
        }
        notifyIsland("📖 已追加到今日日记");
      } else {
        const firstLine = raw.split("\n")[0].replace(/#[^\s#]+/g, "").trim().slice(0, 36) || "图片闪念记录";
        const tags = extractTags(raw);
        state.items.unshift({
          id: "it-new-" + Date.now(),
          title: firstLine,
          content: raw || "（附带图片原件）",
          type: state.draft.type,
          status: "inbox",
          starred: state.draft.starred,
          question: raw.includes("？") || raw.includes("?") ? "open" : "none",
          project: state.draft.project,
          tags,
          assets: state.draft.hasImage ? ["移动端截图原件.png"] : [],
          source: "iPhone 快速记录",
          created_at: "刚刚",
          thoughts: []
        });
        notifyIsland("✓ 已保存到拾念收件箱");
      }
      state.draft = { content: "", type: "想法", project: "p-ios", starred: false, hasImage: false };
      state.captureOpen = false;
      render();
      return;
    }

    // 同步冲突选择与保存
    const confPick = t.closest("[data-conf-pick]");
    if (confPick) {
      state.conflictChoice = confPick.dataset.confPick;
      render();
      return;
    }
    if (t.id === "btnResolveConflict") {
      state.hasConflict = false;
      state.conflictOpen = false;
      state.syncState = "冲突已合并 · 刚刚";
      notifyIsland("✓ 已保存合并新版本");
      render();
      return;
    }

    // 左侧工作台快捷演示场景跳转
    const presetBtn = t.closest("[data-preset]");
    if (presetBtn) {
      document.querySelectorAll(".preset-btn").forEach((b) => b.classList.remove("active"));
      presetBtn.classList.add("active");
      const p = presetBtn.dataset.preset;
      state.captureOpen = false;
      state.conflictOpen = false;
      state.detailId = null;
      if (p === "today") {
        state.tab = "today";
        state.todaySeg = "recent";
      } else if (p === "capture") {
        state.captureOpen = true;
      } else if (p === "prompt") {
        state.detailId = "it-2";
      } else if (p === "thoughts") {
        state.detailId = "it-1";
      } else if (p === "review") {
        state.tab = "action";
        state.actionSeg = "review";
      } else if (p === "conflict") {
        state.tab = "profile";
        state.settingsPage = null;
        state.conflictOpen = true;
      } else if (p === "settings") {
        state.tab = "profile";
        state.settingsPage = null;
      }
      render();
    }
  });

  // 输入实时同步（避免整页重绘丢失光标）
  document.addEventListener("input", (e) => {
    const t = e.target;
    if (t.id === "searchInput") {
      state.query = t.value;
      const pos = t.selectionStart;
      render();
      const next = $("searchInput");
      if (next) {
        next.focus();
        next.setSelectionRange(pos, pos);
      }
    } else if (t.id === "captureInput") {
      state.draft.content = t.value;
      const tags = extractTags(t.value);
      const bar = $("detectedTagsBar");
      if (bar) {
        bar.innerHTML = tags.length
          ? tags.map((x) => `<span class="tag-chip" style="color:var(--accent-ink)">#${esc(x)}</span>`).join("")
          : '<span style="font-size:11.5px;color:var(--m)">草稿已实时暂存到本地沙盒</span>';
      }
    } else if (t.dataset?.varInput) {
      state.promptVars[t.dataset.varInput] = t.value;
    } else if (t.dataset?.cfgInput) {
      state.cfg[t.dataset.cfgInput] = t.value;
    }
  });

  document.addEventListener("change", (e) => {
    if (e.target.id === "draftProjectSelect") {
      state.draft.project = e.target.value;
    }
  });

  document.addEventListener("submit", (e) => {
    if (e.target.id === "taskForm") {
      e.preventDefault();
      const inp = $("newTaskInput");
      const val = (inp?.value || "").trim();
      if (!val) return;
      state.tasks.unshift({
        id: "tk-" + Date.now(),
        text: val,
        done: false,
        itemTitle: "收件箱新建记录",
        due: "今天",
        bark: state.barkPush
      });
      notifyIsland("✓ 已新建待办并同步收件箱");
      render();
    }
  });

  window.addEventListener("DOMContentLoaded", render);
})();
