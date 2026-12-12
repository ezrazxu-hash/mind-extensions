import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync } from 'node:fs'

const target = 'x86_64-pc-windows-msvc'
const env = { ...process.env, CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS: '-C target-feature=+crt-static' }
// Let Cargo select the Visual Studio toolchain, even if the shell defaults to Clang.
delete env.CC
delete env.CXX
execFileSync('cargo', ['build', '--locked', '--release', '--target', target], { env, stdio: 'inherit' })

const bin = `${env.CARGO_TARGET_DIR || 'target'}/${target}/release`
const output = 'release'
mkdirSync(output, { recursive: true })
try {
  copyFileSync(`${bin}/desktop.exe`, `${output}/拾念.exe`)
  copyFileSync(`${bin}/shinian.exe`, `${output}/shinian.exe`)
} catch (err) {
  if (err.code !== 'EBUSY') throw err
  console.error(`无法覆盖 ${err.dest}，请退出正在使用该文件的程序后重试。`)
  process.exit(1)
}
execFileSync('powershell.exe', ['-NoProfile', '-Command',
  'Compress-Archive -LiteralPath 拾念.exe,shinian.exe -DestinationPath Shinian-win-x64.zip -Force -ErrorAction Stop'
], { cwd: output, stdio: 'inherit' })
console.log(`编译成功！输出目录 ${process.cwd()}/${output}`)
