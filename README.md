# 拾念

Windows 单用户本地想法收集器，范围按 [PRD V0](doc/idea_collector_prd.md) 实现。

## 双击运行（Windows x64）

直接运行 `release/拾念.exe`，或解压 `release/Shinian-win-x64.zip` 后双击其中的 `拾念.exe`。桌面版可单独使用。需要 Agent 接入时，将 `shinian.exe` 保留在同一目录。

界面和 SQLite 已内置，使用时无需 Node.js、Rust 或编译工具。桌面窗口使用系统的 Microsoft Edge WebView2 运行时，缺少 WebView2 的电脑需要先补装。数据保存在用户目录，复制 EXE 不会带走记录。

## 从源码运行和打包

需要 WebView2、Node.js 22.12+、Rust stable MSVC 和 Visual Studio C++ 构建工具（含 Windows SDK）。

双击根目录的 [一键编译.cmd](一键编译.cmd) 即可生成 `release` 目录中的桌面程序、CLI 和 ZIP。首次编译会自动安装项目依赖，可能需要联网。在 PowerShell 中运行 `& .\一键编译.cmd --no-pause` 可跳过结束时的按键等待。

开发时可在项目目录使用 PowerShell 启动调试版。

```powershell
npm ci
npm run desktop
```

脚本调用 `npm run package`，直接覆盖 `release` 根目录中的同名 EXE 和 ZIP。文件被占用时会停止打包并提示退出旧版后重试，不创建版本子目录。

如果本机 CC、CXX 指向没有 Windows SDK 的 Clang，先在当前终端执行 `$env:CC=$null` 和 `$env:CXX=$null`。单独构建和验证用 `npm run build`、`cargo build --locked`、`cargo test --locked`。桌面程序编译时嵌入 dist，修改前端后需要重新构建。桌面和 CLI 默认输出到 target/debug，发布构建可用 `cargo build --locked --release`。

首次使用在设置中创建默认库或选目录。Ctrl+Alt+I 唤起浮窗，Ctrl+Enter 保存，Esc 暂存。Ctrl+K 搜索含归档的记录。关闭主窗口后仍在托盘运行，失败记录可从托盘重试。

## 选区闪存

选中文字或图片，按下并松开 Ctrl+Alt+C。拾念在 PDFgear 中使用 Ctrl+C，其他窗口使用 Ctrl+Insert。只有检测到剪贴板更新才会保存。未复制到内容、切换窗口或系统拒绝发送按键时会提示未保存，不再自动保存旧剪贴板。需要保存已有内容时，右键托盘图标，选择「保存剪贴板」。

复制范围取决于前台应用。有些编辑器在没有选区时会复制当前行。有些应用不支持 Ctrl+Insert，可手动复制后使用托盘的「保存剪贴板」。图片需要应用能复制图片像素，或在资源管理器中选中单个本地 PNG、JPEG、BMP、WebP 文件。图片以静态 PNG 保存在库中，可预览和复制，搜索使用标题、图片说明和备注。

## 数据与扩展

- ui 为 Vue 工作台、浮窗和设置。src/bin 为桌面适配和 CLI。src/lib.rs 负责写入与授权，search.rs 负责查询，library.rs 负责库与配置。
- 配置在 %LOCALAPPDATA%\Shinian\settings.json。默认库为同目录下的 Library\items.db。SQLite 明文保存，失败快照及浮窗草稿仅驻留内存。
- 迁移使用 SQLite 备份并检查完整性，保留旧库。迁移期间请暂停 CLI 写入，切换后再继续。没有跨进程迁移锁，已在执行的写入可能落在旧库。永久删除只影响当前库，也会清除该记录的请求去重信息。
- Agent 读写默认关闭，可分别授权。将 shinian.exe 所在目录加入调用方 PATH 或用绝对路径，按 [Capture Skill](skills/shinian-capture/SKILL.md) 传入 JSON。权限只约束 CLI，无法隔离有文件访问权限的程序。
- 新捕获入口复用 capture，搜索字段集中在 search.rs，后续关联对象可按 item.id 建表。V1 管理、提醒和附件等未纳入本版。
