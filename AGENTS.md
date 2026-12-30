# 项目交付规则（仅限本项目）

每当在本项目中完成一个功能开发或修改（包括前端 `ui/` 或 Rust 后端 `src/` 改动）并验证无误后，必须自动执行以下发布与启动流程，无需等待用户再次询问：

1. **结束占用进程**：如果 `拾念.exe` 正在运行，先结束进程以免覆盖失败：
   ```powershell
   Get-Process -Name '拾念' -ErrorAction SilentlyContinue | Stop-Process -Force
   ```
2. **重新编译覆盖**：在项目根目录执行无暂停模式的编译脚本，更新 `release\拾念.exe`：
   ```powershell
   cmd /c "一键编译.cmd --no-pause"
   ```
3. **启动程序（脱离终端会话）**：编译成功后通过 `Win32_Process.Create` 独立启动最新的可执行文件（避免 `Start-Process` 随命令会话结束被回收），并确认进程存活：
   ```powershell
   Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = '"D:\Projects\mind-extensions\release\拾念.exe"'; CurrentDirectory = 'D:\Projects\mind-extensions\release' }
   ```

# 远程 Mac 编译与验证环境

当用户提到“连接该 Mac”、“在 Mac 上编译/配置/验证”或涉及 macOS / iOS / iPadOS 构建任务时：

1. **读取本地凭证**：直接读取项目根目录下的未入库文件 `.local/mac-remote.json`，其中保存了远程 Mac 的 IP、SSH 别名（`mac-shinian`）、用户名、SSH 免密私钥路径、sudo 密码及远程工作目录。
2. **Git 安全红线**：`.local/` 目录已通过 `.gitignore` 和 `.git/info/exclude` 双重排除。**绝对禁止**将 `.local/` 内的密码、IP 或凭证复制到任何受 Git 追踪的文件中，严禁将其提交（commit）或推送（push）到任何代码仓库。
