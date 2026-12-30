# 一键同步至局域网 Mac (mac-shinian) 编译并在 iPhone 17 Pro 模拟器启动验证
$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$TarPath = Join-Path $RepoRoot ".local\sync_src.tar.gz"
$SshExe = "D:\Program Files (x86)\Git\usr\bin\ssh.exe"
$ScpExe = "D:\Program Files (x86)\Git\usr\bin\scp.exe"

New-Item -ItemType Directory -Force -Path (Join-Path $RepoRoot ".local") | Out-Null
Remove-Item $TarPath -Force -ErrorAction SilentlyContinue

Push-Location $RepoRoot
try {
  tar.exe -czf $TarPath `
    --exclude="./.git" `
    --exclude="./.local" `
    --exclude="./target" `
    --exclude="./node_modules" `
    --exclude="./release" `
    --exclude="./dist" `
    --exclude="./.cargo-home" `
    --exclude="./.npm-cache" `
    --exclude="./platforms/ios/node_modules" `
    --exclude="./platforms/ios/dist" `
    --exclude="./platforms/ios/src-tauri/target" `
    --exclude="./platforms/ios/src-tauri/gen" `
    .
} finally {
  Pop-Location
}

& $ScpExe -q $TarPath "mac-shinian:/tmp/sync_src.tar.gz"
Remove-Item $TarPath -Force -ErrorAction SilentlyContinue

$RemoteCmd = @'
set -euo pipefail
export PATH="$HOME/.local/node22/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
cd "$HOME/Projects/mind-extensions"
tar -xzf /tmp/sync_src.tar.gz
rm -f /tmp/sync_src.tar.gz
cd "$HOME/Projects/mind-extensions/platforms/ios"
mkdir -p public
if [ ! -f public/sim-cjk.ttf ] && [ -f "/System/Library/Fonts/Supplemental/Arial Unicode.ttf" ]; then
  cp -f "/System/Library/Fonts/Supplemental/Arial Unicode.ttf" public/sim-cjk.ttf
fi
npx tauri ios build --target aarch64-sim --no-sign --ci
APP_PATH="$HOME/Projects/mind-extensions/platforms/ios/src-tauri/gen/apple/build/arm64-sim/Shinian.app"
/usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName 拾念" "$APP_PATH/Info.plist" 2>/dev/null || \
  /usr/libexec/PlistBuddy -c "Add :CFBundleDisplayName string 拾念" "$APP_PATH/Info.plist"
SIM_UDID="B530D706-744E-4854-8227-6821D16EBCBA"
xcrun simctl boot "$SIM_UDID" 2>/dev/null || true
open -a Simulator || true
xcrun simctl terminate "$SIM_UDID" com.shinian.ios 2>/dev/null || true
xcrun simctl install "$SIM_UDID" "$APP_PATH"
xcrun simctl launch "$SIM_UDID" com.shinian.ios
'@.Replace("`r`n", "`n")

$RemoteScript = Join-Path $RepoRoot ".local\run_remote_sim.sh"
[System.IO.File]::WriteAllText($RemoteScript, $RemoteCmd, (New-Object System.Text.UTF8Encoding($false)))
& $ScpExe -q $RemoteScript "mac-shinian:/tmp/run_remote_sim.sh"
Remove-Item $RemoteScript -Force -ErrorAction SilentlyContinue
& $SshExe -o BatchMode=yes mac-shinian "chmod +x /tmp/run_remote_sim.sh && zsh /tmp/run_remote_sim.sh && rm -f /tmp/run_remote_sim.sh"
