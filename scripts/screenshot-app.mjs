// Captura a janela do app nativo em execução (Windows) para conferir o visual.
// Uso: node scripts/screenshot-app.mjs <saida.png> [largura] [altura]
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn, execFileSync } from 'node:child_process';

const outPng = path.resolve(process.argv[2] || path.join(os.tmpdir(), 'studio-app.png'));
const exe = path.resolve('target/debug/opencode-provider-studio.exe');
if (!fs.existsSync(exe)) {
  console.error('Binário não encontrado:', exe, '— rode `cargo build -p studio-app` antes.');
  process.exit(1);
}
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'studio-shot-'));
const cfg = path.join(dir, 'opencode.jsonc');
fs.copyFileSync(path.resolve('test/fixtures/opencode.jsonc'), cfg);

const child = spawn(exe, ['--config', cfg, '--no-reload'], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
try {
  await sleep(2500);
  const ps = `
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$p = Get-Process -Id ${child.pid} -ErrorAction Stop
$h = $p.MainWindowHandle
if ($h -eq [IntPtr]::Zero) { $p.Refresh(); $h = $p.MainWindowHandle }
[Win]::ShowWindow($h, 9) | Out-Null
[Win]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 0x0003) | Out-Null
[Win]::BringWindowToTop($h) | Out-Null
[Win]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 900
$r = New-Object Win+RECT
[Win]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.Right - $r.Left; $hgt = $r.Bottom - $r.Top
if ($w -le 0 -or $hgt -le 0) { throw "janela sem tamanho: $($p.MainWindowHandle)" }
$bmp = New-Object System.Drawing.Bitmap($w, $hgt)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size)
$bmp.Save('${outPng.replace(/'/g, "''")}', [System.Drawing.Imaging.ImageFormat]::Png)
Write-Output "$w x $hgt"
`;
  const res = execFileSync('powershell', ['-NoProfile', '-Command', ps], { encoding: 'utf8' });
  console.log('janela:', res.trim(), '| screenshot:', outPng, fs.statSync(outPng).size, 'bytes');
} finally {
  child.kill();
  await sleep(400);
  try { fs.rmSync(dir, { recursive: true, force: true }); } catch {}
}
