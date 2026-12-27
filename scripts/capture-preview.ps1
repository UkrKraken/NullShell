# Run only on a disposable hosted Windows runner. Capture the client area of
# the release process we start, never the screen or another program's window.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This test requires a fresh GitHub-hosted Windows runner.'
}

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'dist\unpacked\NullShell.exe'
$dest = Join-Path $root 'dist\preview'
$profileDir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'NullShell'
if (Test-Path -LiteralPath $profileDir) { throw 'A NullShell profile already exists.' }
$null = New-Item -ItemType Directory -Path $dest
$null = New-Item -ItemType Directory -Path $profileDir
$config = Join-Path $profileDir 'config.toml'
$defaults = Get-Content -LiteralPath (Join-Path $root 'config\default.toml') -Raw -Encoding utf8

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class PreviewWindow {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern int GetClassName(IntPtr hwnd, StringBuilder name, int size);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect area);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp,
                                            uint flags, uint timeout, out IntPtr result);
    public static bool IsPreview(IntPtr hwnd, int expectedPid) {
        var name = new StringBuilder(64);
        return hwnd != IntPtr.Zero && GetWindowThreadProcessId(hwnd, out uint pid) != 0
            && pid == expectedPid && GetClassName(hwnd, name, name.Capacity) > 0
            && name.ToString() == "NullShell.Preview.1";
    }
    public static void Demo(IntPtr hwnd) {
        // WM_KEYDOWN, VK_F6. No keyboard injection or global focus changes.
        if (SendMessageTimeout(hwnd, 0x100, (IntPtr)0x75, (IntPtr)1, 2, 3000, out _) == IntPtr.Zero)
            throw new TimeoutException("The preview did not accept F6.");
    }
}
'@

function Test-PreviewFrame($Bitmap, [string]$Theme) {
    # Reject blank, stale, or wrong-theme frames. Check the number glyphs
    # above each panel's centre, leaving room for font rasterization differences.
    $expected = if ($Theme -eq 'dark') { 0x15171D } else { 0xEEF0F5 }
    if (($Bitmap.GetPixel(8, 8).ToArgb() -band 0xffffff) -ne $expected) { return $false }
    $scale = [Math]::Min(($Bitmap.Width - 52) / 1920, ($Bitmap.Height - 216) / 1040)
    $cx = $Bitmap.Width / 2
    $cy = ($Bitmap.Height - 16) / 2
    foreach ($i in 0, 1, 2) {
        $x = [int]($cx + @(-478, 478, 478)[$i] * $scale)
        $y = [int]($cy + @(0, -258, 258)[$i] * $scale)
        $sample = $Bitmap.GetPixel($x - 36, $y).GetBrightness()
        $contrast = 0
        for ($dy = -30; $dy -lt 0; $dy += 2) {
            for ($dx = -20; $dx -lt 20; $dx += 2) {
                if ([Math]::Abs($Bitmap.GetPixel($x + $dx, $y + $dy).GetBrightness() - $sample) -gt 0.2) {
                    $contrast++
                }
            }
        }
        if ($contrast -lt 12) { return $false }
    }
    return $true
}

function Save-Preview([IntPtr]$Window, [int]$ProcessId, [string]$Theme) {
    $rect = [PreviewWindow+Rect]::new()
    if (-not [PreviewWindow]::GetClientRect($Window, [ref]$rect) -or $rect.Right -lt 520 -or $rect.Bottom -lt 340) {
        throw 'The preview has no usable client area.'
    }
    $bitmap = [Drawing.Bitmap]::new($rect.Right, $rect.Bottom, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
    try {
        # Capture the window only. Try the compositor first, then regular WM_PRINT.
        foreach ($flags in 3, 1) {
            if (-not [PreviewWindow]::IsPreview($Window, $ProcessId)) { throw 'Lost the preview window.' }
            $g = [Drawing.Graphics]::FromImage($bitmap)
            try {
                $g.Clear([Drawing.Color]::Magenta)
                $dc = $g.GetHdc()
                try { $ok = [PreviewWindow]::PrintWindow($Window, $dc, $flags) }
                finally { $g.ReleaseHdc($dc) }
            } finally { $g.Dispose() }
            if (-not $ok) { continue }

            if (Test-PreviewFrame $bitmap $Theme) {
                $bitmap.Save((Join-Path $dest "$Theme.png"), [Drawing.Imaging.ImageFormat]::Png)
                Write-Host "$Theme, $($bitmap.Width)x$($bitmap.Height), PrintWindow flags $flags, three tile labels detected."
                return
            }
        }
        throw "Could not verify rendered tiles in the $Theme window."
    } finally { $bitmap.Dispose() }
}

foreach ($theme in 'dark', 'light') {
    $defaults.Replace('theme = "dark"', "theme = `"$theme`"") | Set-Content -LiteralPath $config -Encoding utf8NoBOM
    $app = Start-Process -FilePath $exe -ArgumentList "--preview" -PassThru
    $window = [IntPtr]::Zero
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(20)
        do {
            Start-Sleep -Milliseconds 200
            $app.Refresh()
            if ($app.HasExited) { throw "Unexpected exit $($app.ExitCode)" }
            if ([PreviewWindow]::IsPreview($app.MainWindowHandle, $app.Id)) {
                $window = $app.MainWindowHandle
                break
            }
        } while ([DateTime]::UtcNow -lt $deadline)
        if ($window -eq [IntPtr]::Zero) { throw 'No NullShell preview window found.' }
        [PreviewWindow]::Demo($window)
        Start-Sleep -Milliseconds 800
        Save-Preview $window $app.Id $theme
    } finally {
        try {
            if ([PreviewWindow]::IsPreview($window, $app.Id)) {
                if (-not $app.CloseMainWindow() -or -not $app.WaitForExit(5000) -or $app.ExitCode -ne 0) {
                    throw 'NullShell did not close normally.'
                }
            }
        } finally { $app.Dispose() }
    }
}
