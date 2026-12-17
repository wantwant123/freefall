# Run only on an isolated Windows CI host.
$ErrorActionPreference = 'Stop'
$files = @(Get-ChildItem "$PSScriptRoot/src-tauri/target/release/bundle/msi/*.msi")
if ($files.Count -ne 1) { throw 'Expected one desktop MSI' }
$msi = $files[0].FullName
function Invoke-Installer([string]$action) {
    $result = Start-Process msiexec.exe -ArgumentList @($action, "`"$msi`"", '/qn', '/norestart', '/l*v', "`"$msi.log`"") -Wait -PassThru
    if ($result.ExitCode -notin @(0,3010)) {
        Select-String -Path "$msi.log" -Pattern 'Return value 3' -Context 10,1
        throw "MSI failed $($result.ExitCode)"
    }
}
Invoke-Installer '/i'
try {
    $exe = Join-Path $env:ProgramFiles 'Freefall Desktop/freefall-desktop.exe'
    if (!(Test-Path $exe)) { throw 'Desktop executable missing' }
    $child = Start-Process $exe -ArgumentList '--smoke-test' -PassThru
    if (!$child.WaitForExit(90000)) { $child.Kill(); throw 'Demo timed out' }
    if ($child.ExitCode -ne 0) { throw "Installed offline demo failed: $($child.ExitCode)" }
    Write-Host 'Installed application and owner-verified offline demo passed'
    $gui = Start-Process $exe -PassThru
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(30)
        do {
            Start-Sleep -Milliseconds 500
            $gui.Refresh()
            if ($gui.HasExited) { throw "GUI exited unexpectedly" }
        } until ($gui.MainWindowTitle -eq 'Freefall Desktop' -or [DateTime]::UtcNow -gt $deadline)
        if ($gui.MainWindowTitle -ne 'Freefall Desktop') { throw 'GUI window missing' }
        Write-Host 'Desktop window opened'
    } finally {
        if (!$gui.HasExited) {
            $null = $gui.CloseMainWindow()
            if (!$gui.WaitForExit(10000)) { $gui.Kill(); throw 'GUI did not close' }
        }
    }
} finally {
    Invoke-Installer '/x'
}
if (Test-Path $exe) { throw 'Desktop executable remains after uninstall' }
Get-FileHash $msi -Algorithm SHA256 | Format-List
