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
    $gui = Start-Process $exe -ArgumentList '--ui-smoke-test' -PassThru
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(60)
        do {
            Start-Sleep -Milliseconds 500
            $gui.Refresh()
            if ($gui.HasExited) { throw "GUI exited unexpectedly ($($gui.ExitCode))" }
        } until ($gui.MainWindowTitle -eq 'Freefall Desktop - ready' -or [DateTime]::UtcNow -gt $deadline)
        if ($gui.MainWindowTitle -ne 'Freefall Desktop - ready') {
            throw "Vue did not reach the native profile command. Title '$($gui.MainWindowTitle)', responding: $($gui.Responding)"
        }
        Write-Host 'Desktop window opened and Vue reached the native credential store'
        if (!$gui.CloseMainWindow()) { throw 'Window rejected the close request' }
        if (!$gui.WaitForExit(20000)) { throw 'GUI did not close' }
        if ($gui.ExitCode -ne 0) { throw "GUI exited with code $($gui.ExitCode)" }
        Write-Host 'Desktop window closed normally'
    } finally {
        if (!$gui.HasExited) { $gui.Kill(); $gui.WaitForExit() }
    }
} finally {
    Invoke-Installer '/x'
}
if (Test-Path $exe) { throw 'Desktop executable remains after uninstall' }
Get-FileHash $msi -Algorithm SHA256 | Format-List
