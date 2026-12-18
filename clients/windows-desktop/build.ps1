# Build the GUI installer with the same verified runtime as the CLI package.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    npm ci
    if ($LASTEXITCODE) { throw 'npm ci failed' }
    & ../windows/packaging/build-msi.ps1 -StageOnly -HostPython python
    $runtime = Join-Path $PSScriptRoot 'src-tauri/runtime'
    if (Test-Path $runtime) { Remove-Item -LiteralPath $runtime -Recurse -Force }
    New-Item -ItemType Directory $runtime | Out-Null
    Copy-Item ../windows/packaging/out/stage/brain $runtime -Recurse
    Copy-Item ../../LICENSE "$runtime/LICENSE.txt"
    python -I -m pip install --disable-pip-version-check --no-deps --no-compile --only-binary=:all: --require-hashes --index-url https://pypi.org/simple --target "$runtime/brain/python/Lib/site-packages" -r document-requirements.txt
    if ($LASTEXITCODE) { throw 'PDF support could not be packaged' }
    & "$runtime/brain/python/python.exe" -I -B -c "import freefall.desktop_workflow, freefall.server, pypdf"
    if ($LASTEXITCODE) { throw 'desktop module not packaged' }
    npm run tauri -- build --bundles msi --config src-tauri/installer.json -- --locked
    if ($LASTEXITCODE) { throw 'desktop build failed' }
    python -I ../../scripts/ci/check_msi.py imports src-tauri/target/release/freefall-desktop.exe
    if ($LASTEXITCODE) { throw 'desktop needs a Visual C++ runtime DLL' }
} finally {
    Pop-Location
}
