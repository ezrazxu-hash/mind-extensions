@echo off
setlocal
chcp 65001 >nul
pushd "%~dp0" || exit /b 1

where node.exe >nul 2>&1 || goto :missing
where npm.cmd >nul 2>&1 || goto :missing
where cargo.exe >nul 2>&1 || goto :missing

if not defined CARGO_HOME if exist ".cargo-home\registry" set "CARGO_HOME=%CD%\.cargo-home"
if exist ".npm-cache" set "npm_config_cache=%CD%\.npm-cache"

if not exist "node_modules\.bin\vite.cmd" (
    echo 正在安装前端依赖，首次编译可能需要联网。
    if exist ".npm-cache" (
        call npm.cmd ci --prefer-offline --no-audit --no-fund || call npm.cmd ci --no-audit --no-fund || goto :failed
    ) else (
        call npm.cmd ci --no-audit --no-fund || goto :failed
    )
)

echo 正在编译拾念 Windows x64 发布版...
call npm.cmd run package || goto :failed
echo.
echo 主程序 拾念.exe    命令行 shinian.exe    压缩包 Shinian-win-x64.zip
popd
if /i not "%~1"=="--no-pause" pause
exit /b 0

:missing
echo 请安装 Node.js 22.12+（含 npm）和 Rust MSVC，并确认已加入 PATH。
:failed
echo 编译失败。请查看上方错误，并确认已安装 Visual Studio C++ 构建工具和 Windows SDK。
echo 如果输出文件被占用，请从托盘退出 release 目录中的拾念后重试。
popd
if /i not "%~1"=="--no-pause" pause
exit /b 1
