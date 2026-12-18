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
# Inspect the original HWND after each single-instance activation. Do not
# depend on taskbar icon ordering, notification area overflow or screen DPI.
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class PanelProbe {
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr hwnd, int index);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    public static bool Topmost(IntPtr hwnd) { return (GetWindowLongW(hwnd, -20) & 8) != 0; }
    public static int Width(IntPtr hwnd) {
        Rect r;
        return GetClientRect(hwnd, out r) ? r.Right - r.Left : 0;
    }
}
'@
function Invoke-Activation([string]$mode) {
    $other = Start-Process $exe -ArgumentList $mode -PassThru
    if (!$other.WaitForExit(15000)) { $other.Kill(); throw "Second launch failed: $mode" }
    if ($other.ExitCode -ne 0) { throw "Activation failed: $mode" }
}
function Wait-Panel([string]$mode) {
    $until = [DateTime]::UtcNow.AddSeconds(15)
    do {
        Start-Sleep -Milliseconds 200
        if ($gui.HasExited) { throw "GUI exited during $mode" }
        $shown = [PanelProbe]::IsWindowVisible($hwnd)
        $top = [PanelProbe]::Topmost($hwnd)
        $width = [PanelProbe]::Width($hwnd)
        if ($mode -eq 'tray' -and !$shown) { break }
        if ($mode -eq 'floating' -and $shown -and $top -and $width -gt 0 -and $width -lt $initialWidth) { break }
        if ($mode -eq 'main' -and $shown -and !$top -and $width -eq $initialWidth) { break }
        if ([DateTime]::UtcNow -gt $until) {
            throw "Unexpected state for $mode (visible $shown, topmost $top, width $width, initial $initialWidth)"
        }
    } while ($true)
    Write-Host "Verified $mode (visible $shown, topmost $top, width $width)"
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
        $hwnd = $gui.MainWindowHandle
        $initialWidth = [PanelProbe]::Width($hwnd)
        if (!$gui.CloseMainWindow()) { throw 'Window rejected the close request' }
        Wait-Panel 'tray'
        Invoke-Activation '--floating'
        Wait-Panel 'floating'
        Invoke-Activation '--main'
        Wait-Panel 'main'
        Invoke-Activation '--ui-smoke-exit'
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
