# Builds the Windows 10/11 (x64) release into dist/: a portable zip holding one exe and the licence files.
# The C runtime is linked in, so a fresh Windows needs nothing installed first.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$out = "$root\target\dist-windows"
New-Item -ItemType Directory -Force $out, "$root\dist" | Out-Null

# The exe's icon and version details, compiled with the Windows SDK's resource compiler.
$rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" | Sort-Object FullName | Select-Object -Last 1
if (-not $rc) { throw 'rc.exe not found: install the Windows SDK' }
$numbers = ($version -replace '\.', ',') + ',0'
$icon = "$root\assets\icons\crate.ico" -replace '\\', '/'
@"
1 ICON "$icon"
1 VERSIONINFO
FILEVERSION $numbers
PRODUCTVERSION $numbers
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Crate text editor"
      VALUE "FileVersion", "$version"
      VALUE "ProductName", "Crate"
      VALUE "ProductVersion", "$version"
      VALUE "OriginalFilename", "Crate.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"@ | Set-Content -Encoding ascii "$out\crate.rc"
& $rc.FullName /nologo /fo "$out\crate.res" "$out\crate.rc"
if ($LASTEXITCODE) { throw 'rc.exe failed' }

# The compiler records source paths in the program; these keep the builder's own folders out of it.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$sysroot = (rustc --print sysroot).Trim()
# Separated by the unit separator, so that folders with spaces in their names still work.
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', '-C', "link-arg=$out\crate.res",
    "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$sysroot=rust", "--remap-path-prefix=$root=crate") -join [char]0x1f
cargo build --release --manifest-path "$root\Cargo.toml" -p crate-app --target x86_64-pc-windows-msvc --target-dir $out
if ($LASTEXITCODE) { throw 'cargo build failed' }
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS

$name = "crate-$version-windows-x64"
$stage = "$out\$name"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\licenses" | Out-Null
Copy-Item "$out\x86_64-pc-windows-msvc\release\Crate.exe" $stage
Copy-Item "$root\assets\icons\crate.ico" $stage
foreach ($f in 'LICENSE-MIT', 'LICENSE-APACHE', 'THIRD-PARTY.md', 'LICENSES\LGPL-3.0-or-later.txt', 'LICENSES\GPL-3.0.txt') {
    Copy-Item "$root\$f" "$stage\licenses"
}
Copy-Item "$root\crates\crate-app\assets\icons\LICENSE.md" "$stage\licenses\icons-LICENSE.md"
foreach ($f in 'LICENSE.md', 'CREDITS.txt', 'LGPL-2.0-or-later.txt') {
    Copy-Item "$root\crates\crate-app\assets\i18n\$f" "$stage\licenses\translations-$f"
}
Compress-Archive -Path $stage -DestinationPath "$root\dist\$name.zip" -Force
Get-Item "$root\dist\$name.zip" | ForEach-Object { '{0}  {1:N1} MB' -f $_.FullName, ($_.Length / 1MB) }
