# Only operate on this process's tagged, disposable windows on a hosted runner.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_OS -ne 'Windows' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Requires a disposable GitHub-hosted Windows runner.'
}
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'dist\unpacked\NullShell.exe'
$profileDir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'NullShell'
$areaLog = Join-Path $profileDir 'nullshell.log'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Fixture {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect {
        public int Left, Top, Right, Bottom;
        public int Width => Right - Left;
        public int Height => Bottom - Top;
        public override string ToString() => $"{Left},{Top} {Width}x{Height}";
    }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern bool SetProp(IntPtr hwnd, string name, IntPtr value);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
    [DllImport("dwmapi.dll")]
    static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out Rect rect, int size);
    public static Rect Frame(IntPtr hwnd) {
        Marshal.ThrowExceptionForHR(DwmGetWindowAttribute(hwnd,9,out Rect r,16));
        return r;
    }
    public static IntPtr Owned(string name, int pid) {
        IntPtr h=FindWindow(name,null);
        return GetWindowThreadProcessId(h,out uint p)!=0 && p==pid ? h : IntPtr.Zero;
    }
    public static void Command(int pid, bool hotkey, int id) {
        var h=Owned("NullShell.Preview.1",pid);
        if(h==IntPtr.Zero || !PostMessage(h,hotkey?0x312u:0x111u,(IntPtr)id,IntPtr.Zero))
            throw new InvalidOperationException("Lost test controller");
    }
}
'@

$area = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$forms = [Collections.Generic.List[Windows.Forms.Form]]::new()
$initial = @{}
function New-Fixture([int]$Id, [bool]$Tagged = $true) {
    $f = [Windows.Forms.Form]::new()
    $forms.Add($f)
    $f.Text = "NullShell   /   Test window 0$Id"
    $f.StartPosition = 'Manual'
    $f.Bounds = [Drawing.Rectangle]::new((30 + 45*$Id), (40 + 30*$Id), 360, 240)
    $f.BackColor = [Drawing.Color]::FromArgb(15,15,16)
    $f.ForeColor = [Drawing.Color]::White
    $f.Font = [Drawing.Font]::new('Consolas',14)
    $f.Add_Paint({
        param($sender, $eventArgs)
        $r = [Fixture]::Frame($sender.Handle)
        $text = "HWND   $($sender.Handle)`nX      $($r.Left)`nY      $($r.Top)`nSIZE   $($r.Width) x $($r.Height)"
        $eventArgs.Graphics.DrawString($text,$sender.Font,[Drawing.Brushes]::Gainsboro,24,24)
    })
    if ($Tagged -and ![Fixture]::SetProp($f.Handle,'NullShell.TestFixture',[IntPtr]1)) {
        throw 'Could not tag fixture.'
    }
    $f.Show()
    $initial[$Id] = $f.Bounds
    return $f
}

function Wait-For([string]$Step,[scriptblock]$Check) {
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    do {
        [Windows.Forms.Application]::DoEvents()
        if (& $Check) { Write-Host "PASS $Step"; return }
        Start-Sleep -Milliseconds 8
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Timed out at $Step"
}

function Select-Fixture($Form) {
    $Form.Activate()
    $null = [Fixture]::SetForegroundWindow($Form.Handle)
    Wait-For 'fixture focus' { [Fixture]::GetForegroundWindow() -eq $Form.Handle }
}

function Save-Fixtures($Windows) {
    # Print each test HWND at its measured screen coordinates. Leave other
    # pixels black. No desktop or unrelated window is ever captured.
    $image = [Drawing.Bitmap]::new($area.Width,$area.Height,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $canvas = [Drawing.Graphics]::FromImage($image)
    try {
        $canvas.Clear([Drawing.Color]::Black)
        foreach ($f in $Windows) {
            $f.Refresh()
            $bmp = [Drawing.Bitmap]::new($f.Width,$f.Height,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
            $g = [Drawing.Graphics]::FromImage($bmp)
            try {
                $dc = $g.GetHdc()
                try { $ok = [Fixture]::PrintWindow($f.Handle,$dc,2) } finally { $g.ReleaseHdc($dc) }
                if (!$ok) { throw 'PrintWindow failed.' }
                $canvas.DrawImageUnscaled($bmp, ($f.Left - $area.Left), ($f.Top - $area.Top))
            } finally { $g.Dispose(); $bmp.Dispose() }
        }
        $image.Save((Join-Path $root 'dist\preview\tiling.png'),[Drawing.Imaging.ImageFormat]::Png)
    } finally { $canvas.Dispose(); $image.Dispose() }
}

$app = $null
try {
    $untagged = New-Fixture 4 $false
    $a = New-Fixture 1
    $app = Start-Process -FilePath $exe -ArgumentList "--test-windows $PID" -PassThru
    Wait-For 'initial layout' { [Fixture]::Frame($a.Handle).Width -ge $area.Width-20 }
    $b = New-Fixture 2
    Wait-For 'insert second window' {
        $left = [Fixture]::Frame($a.Handle)
        $right = [Fixture]::Frame($b.Handle)
        [Math]::Abs($right.Left-$left.Right-8) -le 2 -and [Math]::Abs($left.Width-$right.Width) -le 2
    }
    Select-Fixture $b
    # Target only this instance's registered WM_HOTKEY handlers. No global keystrokes.
    [Fixture]::Command($app.Id,$true,113) # next horizontal divider
    $c = New-Fixture 3
    Wait-For 'horizontal split, two gaps and work area' {
        $left = [Fixture]::Frame($a.Handle)
        $top = [Fixture]::Frame($b.Handle)
        $bottom = [Fixture]::Frame($c.Handle)
        [Math]::Abs($top.Left-$left.Right-8) -le 2 -and [Math]::Abs($bottom.Top-$top.Bottom-8) -le 2 -and
        [Math]::Abs($left.Left-$area.Left-8) -le 2 -and [Math]::Abs($top.Top-$area.Top-8) -le 2 -and
        [Math]::Abs($area.Bottom-$bottom.Bottom-8) -le 2 -and [Math]::Abs($area.Right-$bottom.Right-8) -le 2
    }
    Select-Fixture $c
    Wait-For 'focus frame' { [Fixture]::Owned('NullShell.FocusFrame',$app.Id) -ne [IntPtr]::Zero }
    Save-Fixtures @($a,$b,$c)
    $oldHeight = $c.Height
    [Fixture]::Command($app.Id,$true,114)
    Wait-For 'grow' { $c.Height -gt $oldHeight+5 }
    [Fixture]::Command($app.Id,$true,108)
    Wait-For 'swap up' { $c.Top -lt $b.Top }
    [Fixture]::Command($app.Id,$true,111)
    Wait-For 'float and restore' { $c.Bounds.Equals($initial[3]) -and $b.Height -gt $area.Height-30 }
    Select-Fixture $c
    [Fixture]::Command($app.Id,$true,111)
    Wait-For 'retile' { !$c.Bounds.Equals($initial[3]) -and $b.Height -lt $area.Height-40 }
    $c.Close()
    Wait-For 'compact after close' { $b.Height -gt $area.Height-30 }
    $b.WindowState = 'Minimized'
    Wait-For 'minimized window excluded' { $a.Width -gt $area.Width-30 -and $b.WindowState -eq 'Minimized' }
    $b.WindowState = 'Normal'
    Wait-For 'readmit restored window' { $a.Width -lt $area.Width-40 -and $b.Left -gt $a.Left+100 }
    [Fixture]::Command($app.Id,$true,102)
    Wait-For 'emergency pause and original bounds' { $a.Bounds.Equals($initial[1]) -and $b.Bounds.Equals($initial[2]) }
    [Fixture]::Command($app.Id,$false,9)
    Wait-For 'resume from menu' { !$a.Bounds.Equals($initial[1]) -and !$b.Bounds.Equals($initial[2]) }
    [Fixture]::Command($app.Id,$false,8)
    Wait-For 'normal exit and original bounds' { $app.HasExited -and $a.Bounds.Equals($initial[1]) -and $b.Bounds.Equals($initial[2]) }
    if ($app.ExitCode -ne 0 -or !$untagged.Bounds.Equals($initial[4])) { throw 'Incorrect exit or out-of-scope move' }
} catch {
    $info = @($forms | Where-Object { !$_.IsDisposed } | ForEach-Object { [Fixture]::Frame($_.Handle).ToString() })
    $events = if (Test-Path $areaLog) { (Get-Content $areaLog -Tail 8) -join ', ' }
    Write-Host "::error::Line $($_.InvocationInfo.ScriptLineNumber) $($_.Exception.Message) | $area | $info | $events"
    throw
} finally {
    if ($app) {
        if (!$app.HasExited -and [Fixture]::Owned('NullShell.Preview.1',$app.Id) -ne [IntPtr]::Zero) {
            [Fixture]::Command($app.Id,$false,8)
        }
        $app.Dispose()
    }
    foreach ($f in $forms) { $f.Dispose() }
}
