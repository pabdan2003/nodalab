param(
    [string]$Python = "py",
    [string]$ISCC = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Version = ([regex]::Match((Get-Content "pyproject.toml" -Raw), '(?m)^\s*version\s*=\s*"([^"]+)"\s*$')).Groups[1].Value
if (-not $Version) {
    throw "Could not determine the application version."
}

$NativeLibrary = & $Python scripts/build_native.py
if ($LASTEXITCODE -ne 0) {
    throw "Rust engine build failed."
}

& $Python -m PyInstaller `
    --noconfirm `
    --clean `
    --windowed `
    --onedir `
    --name NODALAB `
    --collect-all cascadio `
    --collect-submodules trimesh.exchange `
    --icon assets\nodalab.ico `
    --add-binary "$NativeLibrary;nodalab/engine" `
    --add-data "nodalab/assets/cmos-demo.spice;nodalab/assets" `
    --add-data "nodalab/assets/nodalab.png;nodalab/assets" `
    --add-data "nodalab/translations;nodalab/translations" `
    --add-data "themes;themes" `
    main.py
if ($LASTEXITCODE -ne 0) {
    throw "PyInstaller failed."
}

& $Python scripts/package_qt_notices.py "dist\NODALAB\Licenses"
if ($LASTEXITCODE -ne 0) {
    throw "Qt license packaging failed."
}

$check = Start-Process -FilePath "dist/NODALAB/NODALAB.exe" -ArgumentList "--check-mos" -Wait -PassThru
if ($check.ExitCode -ne 0) { throw "Packaged MOS simulation failed." }

if (-not $ISCC) {
    $ISCC = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
}
if (-not $ISCC -or -not (Test-Path $ISCC)) {
    throw "Inno Setup 6+ is required. Install it, then ensure ISCC.exe is on PATH or pass -ISCC <path>."
}

& $ISCC "/DAppVersion=$Version" "packaging\windows\NODALAB.iss"
if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup failed."
}
