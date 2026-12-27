[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\target\x86_64-pc-windows-msvc\release\nullshell.exe')
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::UserInteractive) {
    throw 'Run in an interactive Windows test session.'
}
if (Get-Process -Name nullshell -ErrorAction SilentlyContinue) {
    throw 'Close the existing instance before testing.'
}

# Never send keys to the foreground window or terminate a process by name.
$exe = (Resolve-Path -LiteralPath $Executable).Path
if ([IO.Path]::GetFileName($exe) -ne 'nullshell.exe') { throw 'Expected nullshell.exe.' }
$app = Start-Process -FilePath $exe -ArgumentList "--preview" -PassThru
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        Start-Sleep -Milliseconds 200
        $app.Refresh()
        if ($app.HasExited) { throw 'Process exited before the preview was ready.' }
        if ($app.MainWindowHandle -ne [IntPtr]::Zero -and $app.MainWindowTitle -like 'NullShell  *' -and $app.Responding) {
            if (-not $app.CloseMainWindow()) { throw 'Preview could not be closed normally.' }
            if (-not $app.WaitForExit(5000)) { throw 'Preview did not exit within five seconds.' }
            if ($app.ExitCode -ne 0) { throw "Exit code $($app.ExitCode)" }
            Write-Output 'PASS: preview window responded and closed normally. Tray and rendering still require manual testing.'
            return
        }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'Expected preview not found. Check the test session for a dialog and close the test instance manually.'
} finally {
    $app.Dispose()
}
