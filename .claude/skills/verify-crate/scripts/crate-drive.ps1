<#
Drive crate like a user: real window, real keyboard and mouse input, screenshots.
State lives in verify-evidence\<run>\run.json. See ..\SKILL.md.

  crate-drive.ps1 launch  -Run r1 [-Fixture a.rs,b.txt] [-Open a.rs:3] [-Relaunch]
  crate-drive.ps1 doctor  -Run r1
  crate-drive.ps1 key     -Run r1 ctrl+f enter ...
  crate-drive.ps1 type    -Run r1 'literal text'
  crate-drive.ps1 click   -Run r1 640 400 [right|double|triple|shift|alt]   (pixels in the screenshot)
  crate-drive.ps1 shot    -Run r1 01-name
  crate-drive.ps1 close   -Run r1                  (closes the window; keeps state)
  crate-drive.ps1 cleanup -Run r1                  (stops the app, removes scratch, keeps evidence)
#>
param(
    [Parameter(Mandatory, Position = 0)]
    [ValidateSet('launch', 'doctor', 'key', 'type', 'click', 'shot', 'maximize', 'close', 'cleanup')]
    [string]$Command,
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9_-]+$')][string]$Run,
    [string[]]$Fixture = @(),
    [string[]]$Open = @(),
    [switch]$Relaunch,
    [Parameter(Position = 1, ValueFromRemainingArguments)][string[]]$Rest = @()
)
$ErrorActionPreference = 'Stop'
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..\..')).Path
$Exe = Join-Path $Repo 'target\release\Crate.exe'
$Evidence = Join-Path $Repo "verify-evidence\$Run"
$Scratch = Join-Path $env:TEMP "crate-verify\$Run"
$StateFile = Join-Path $Evidence 'run.json'

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CrateWin {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool attach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint f);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint f, IntPtr e);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint code, uint type);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern short VkKeyScan(char c);
}
'@
[void][CrateWin]::SetProcessDPIAware()

function Get-RunState {
    if (-not (Test-Path $StateFile)) { throw "No run '$Run'. Launch it first." }
    Get-Content $StateFile -Raw | ConvertFrom-Json
}

# Only returns a process this run started (same PID, image and start time).
function Get-RunProcess($state) {
    $p = Get-Process -Id $state.pid -ErrorAction SilentlyContinue
    if ($p -and $p.Path -eq $Exe -and $p.StartTime.Ticks -eq $state.startTicks) { $p }
}

function Get-RunWindow {
    $p = Get-RunProcess (Get-RunState)
    if (-not $p) { throw "The app for run '$Run' is not running." }
    if ($p.MainWindowHandle -eq 0) { throw 'The app has no window yet.' }
    $p.MainWindowHandle
}

# Input goes to whatever window has focus, so refuse to send unless that is ours.
function Set-RunFocus($h) {
    if ([CrateWin]::GetForegroundWindow() -ne $h) {
        $ignored = [uint32]0
        $fg = [CrateWin]::GetWindowThreadProcessId([CrateWin]::GetForegroundWindow(), [ref]$ignored)
        $me = [CrateWin]::GetCurrentThreadId()
        [void][CrateWin]::AttachThreadInput($me, $fg, $true)
        if ([CrateWin]::IsIconic($h)) { [void][CrateWin]::ShowWindow($h, 9) }
        [void][CrateWin]::BringWindowToTop($h)
        [void][CrateWin]::SetForegroundWindow($h)
        [void][CrateWin]::AttachThreadInput($me, $fg, $false)
        Start-Sleep -Milliseconds 250
    }
    if ([CrateWin]::GetForegroundWindow() -ne $h) {
        # Windows' foreground lock refused; click our own title bar as a user would.
        [void][CrateWin]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 3)   # topmost
        try {
            $r = New-Object CrateWin+RECT
            [void][CrateWin]::GetWindowRect($h, [ref]$r)
            $pt = New-Object CrateWin+POINT
            $pt.X = [int](($r.L + $r.R) / 2); $pt.Y = $r.T + 15
            if ([CrateWin]::GetAncestor([CrateWin]::WindowFromPoint($pt), 2) -eq $h) {
                [void][CrateWin]::SetCursorPos($pt.X, $pt.Y)
                [CrateWin]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
                [CrateWin]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
                Start-Sleep -Milliseconds 600   # avoid a later click reading as a double-click
            }
        }
        finally { [void][CrateWin]::SetWindowPos($h, [IntPtr](-2), 0, 0, 0, 0, 3) }
    }
    if ([CrateWin]::GetForegroundWindow() -ne $h) {
        throw 'Could not focus the Crate window; no input was sent.'
    }
}

function Send-Vk([byte]$vk, [bool]$up) {
    $flags = 0
    if ($vk -in 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2E, 0xA5) { $flags = 1 }  # extended keys
    if ($up) { $flags = $flags -bor 2 }
    [CrateWin]::keybd_event($vk, [byte][CrateWin]::MapVirtualKey($vk, 0), $flags, [IntPtr]::Zero)
}

function Send-Chord($h, [byte[]]$mods, [byte]$vk) {
    Set-RunFocus $h
    try {
        foreach ($m in $mods) { Send-Vk $m $false }
        if ($mods) { Start-Sleep -Milliseconds 80 }   # a person holds the modifier before the key
        Send-Vk $vk $false
        Send-Vk $vk $true
    }
    finally {
        foreach ($m in $mods) { Send-Vk $m $true }
    }
    Start-Sleep -Milliseconds 60
}

$Named = @{
    enter = 0x0D; esc = 0x1B; tab = 0x09; backspace = 0x08; delete = 0x2E; space = 0x20
    left = 0x25; up = 0x26; right = 0x27; down = 0x28; home = 0x24; end = 0x23
    pageup = 0x21; pagedown = 0x22; backtick = 0xC0
}
$Mods = @{ ctrl = 0x11; shift = 0x10; alt = 0x12 }

switch ($Command) {
    'launch' {
        if (-not (Test-Path $Exe)) { throw "Build first: cargo build --release -p crate-app" }
        if ($Relaunch) {
            if (Get-RunProcess (Get-RunState)) { throw "Run '$Run' is still open; close it first." }
        }
        elseif ((Test-Path $Evidence) -or (Test-Path $Scratch)) {
            throw "Run '$Run' already exists. Pick a new -Run name."
        }
        $work = Join-Path $Scratch 'work'
        $local = Join-Path $Scratch 'localappdata'
        New-Item -ItemType Directory -Force $Evidence, $work, $local | Out-Null
        if (-not $Relaunch) {
            foreach ($f in $Fixture) { Copy-Item (Join-Path $Repo $f) $work }
        }
        $args_ = @($Open | ForEach-Object { '"' + $_ + '"' })
        $old = $env:LOCALAPPDATA
        try {
            $env:LOCALAPPDATA = $local   # isolates the .katesession autosave
            $start = @{ FilePath = $Exe; WorkingDirectory = $work; PassThru = $true }
            if ($args_.Count) { $start.ArgumentList = $args_ }
            $p = Start-Process @start
        }
        finally { $env:LOCALAPPDATA = $old }
        for ($i = 0; $i -lt 100; $i++) {
            Start-Sleep -Milliseconds 100
            $p.Refresh()
            if ($p.HasExited) { throw "The app exited with code $($p.ExitCode)." }
            if ($p.MainWindowHandle -ne 0) { break }
        }
        @{ pid = $p.Id; startTicks = $p.StartTime.Ticks; scratch = $Scratch } |
            ConvertTo-Json | Set-Content $StateFile -Encoding utf8
        if ($p.MainWindowHandle -eq 0) { throw 'No window after 10 s. Run cleanup.' }
        Start-Sleep -Milliseconds 700   # first paint and highlight
        "launched pid=$($p.Id) work=$work sessions=$local\kate\sessions evidence=$Evidence"
    }
    'doctor' {
        $state = Get-RunState
        $p = Get-RunProcess $state
        if (-not $p) { throw "FAIL: the app for run '$Run' is not running." }
        if (-not $p.Responding) { throw 'FAIL: the window is not responding.' }
        $newest = Get-ChildItem (Join-Path $Repo 'crates'), (Join-Path $Repo 'Cargo.toml') -Recurse -File |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if ($newest.LastWriteTime -gt (Get-Item $Exe).LastWriteTime) {
            throw "FAIL: $($newest.FullName) is newer than the exe. Close, rebuild, relaunch."
        }
        "OK pid=$($p.Id) title='$($p.MainWindowTitle)' exe=$Exe"
    }
    'key' {
        $h = Get-RunWindow
        foreach ($chord in $Rest) {
            $parts = $chord.ToLower() -split '\+'
            $last = $parts[-1]
            $m = @($parts | Select-Object -SkipLast 1 | ForEach-Object {
                    if (-not $Mods.ContainsKey($_)) { throw "Unknown modifier '$_'" }
                    [byte]$Mods[$_] })
            if ($Named.ContainsKey($last)) { $vk = $Named[$last] }
            elseif ($last -match '^[a-z0-9]$') { $vk = [byte][char]$last.ToUpper() }
            else { throw "Unknown key '$last'" }
            Send-Chord $h $m $vk
        }
        Start-Sleep -Milliseconds 300
    }
    'type' {
        $h = Get-RunWindow
        foreach ($c in ($Rest -join ' ').ToCharArray()) {
            $scan = [CrateWin]::VkKeyScan($c)
            if ($scan -eq -1) { throw "No key on this layout types '$c'." }
            $state = ($scan -shr 8) -band 0xFF
            $m = @()
            if ($state -band 1) { $m += [byte]0x10 }
            if ($state -band 2) { $m += [byte]0x11 }
            if ($state -band 4) { $m += [byte]0x12 }
            if (($state -band 6) -eq 6) { $m = @($m | Where-Object { $_ -ne 0x12 }) + [byte]0xA5 }   # AltGr is right Alt
            Send-Chord $h $m ([byte]($scan -band 0xFF))
        }
        Start-Sleep -Milliseconds 300
    }
    'click' {
        $h = Get-RunWindow
        $pt = New-Object CrateWin+POINT
        $pt.X = [int]$Rest[0]; $pt.Y = [int]$Rest[1]
        $r = New-Object CrateWin+RECT
        [void][CrateWin]::GetClientRect($h, [ref]$r)
        if ($pt.X -lt 0 -or $pt.Y -lt 0 -or $pt.X -ge $r.R -or $pt.Y -ge $r.B) { throw 'Point is outside the window.' }
        Set-RunFocus $h
        [void][CrateWin]::ClientToScreen($h, [ref]$pt)
        [void][CrateWin]::SetCursorPos($pt.X, $pt.Y)
        Start-Sleep -Milliseconds 150
        # A third word: right, double, triple, shift or alt.
        $how = "$($Rest[2])"
        if ($how -notin '', 'right', 'double', 'triple', 'shift', 'alt') { throw "Unknown kind of click '$how'." }
        $down, $up = if ($how -eq 'right') { 8, 16 } else { 2, 4 }
        $times = @{ double = 2; triple = 3 }[$how]
        if (-not $times) { $times = 1 }
        try {
            if ($Mods[$how]) { Send-Vk $Mods[$how] $false; Start-Sleep -Milliseconds 80 }
            for ($i = 0; $i -lt $times; $i++) {
                [CrateWin]::mouse_event($down, 0, 0, 0, [IntPtr]::Zero)
                Start-Sleep -Milliseconds 40
                [CrateWin]::mouse_event($up, 0, 0, 0, [IntPtr]::Zero)
                Start-Sleep -Milliseconds 60
            }
        }
        finally { if ($Mods[$how]) { Send-Vk $Mods[$how] $true } }
        Start-Sleep -Milliseconds 400
    }
    'shot' {
        $h = Get-RunWindow
        $r = New-Object CrateWin+RECT
        [void][CrateWin]::GetClientRect($h, [ref]$r)
        $bmp = New-Object System.Drawing.Bitmap $r.R, $r.B
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $dc = $g.GetHdc()
        $ok = [CrateWin]::PrintWindow($h, $dc, 3)   # client area, full content
        $g.ReleaseHdc($dc); $g.Dispose()
        if (-not $ok) { $bmp.Dispose(); throw 'PrintWindow failed.' }
        $file = Join-Path $Evidence "$($Rest[0]).png"
        $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        $file
    }
    'maximize' {
        [void][CrateWin]::ShowWindow((Get-RunWindow), 3)
        Start-Sleep -Milliseconds 800
    }
    'close' {
        $p = Get-RunProcess (Get-RunState)
        if (-not $p) { 'already closed'; break }
        [void]$p.CloseMainWindow()
        if (-not $p.WaitForExit(5000)) { throw 'Did not close in 5 s. Use cleanup.' }
        'closed'
    }
    'cleanup' {
        if (Test-Path $StateFile) {
            $p = Get-RunProcess (Get-RunState)
            if ($p) {
                taskkill /PID $p.Id /T /F | Out-Null   # includes LSP, plugin and shell children
                [void]$p.WaitForExit(5000)
            }
        }
        $work = Join-Path $Scratch 'work'
        $sessions = Join-Path $Scratch 'localappdata\kate\sessions'
        if (Test-Path $work) { Copy-Item $work (Join-Path $Evidence 'work-after') -Recurse -Force }
        if (Test-Path $sessions) { Copy-Item $sessions (Join-Path $Evidence 'sessions-after') -Recurse -Force }
        if (Test-Path $Scratch) { Remove-Item $Scratch -Recurse -Force }
        "cleaned; evidence kept in $Evidence"
    }
}
