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
[Windows.Forms.Application]::SetUnhandledExceptionMode([Windows.Forms.UnhandledExceptionMode]::ThrowException)
Write-Host '::notice::Starting isolated tiling tests'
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
    public static extern int DwmFlush();
    [DllImport("dwmapi.dll")]
    static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out Rect rect, int size);
    [DllImport("user32.dll",EntryPoint="GetWindowLongW")]
    static extern int GetWindowLong(IntPtr hwnd,int index);
    public static int Style(IntPtr hwnd) => GetWindowLong(hwnd,-16);
    [DllImport("user32.dll",EntryPoint="keybd_event")]
    public static extern void Key(byte vk,byte scan,uint flags,ulong extra);
    [DllImport("user32.dll",EntryPoint="mouse_event")]
    public static extern void Button(uint flags,int x,int y,int data,ulong extra);
    // Test the branch for classic ribbon windows in a disposable process.
    // This is a Win32 fixture with matching class names, not Explorer.
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    struct WC {
        public uint style;
        public IntPtr proc;
        public int classBytes,windowBytes;
        public IntPtr instance,icon,cursor,brush,menu;
        public string name;
    }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)]
    static extern IntPtr GetModuleHandle(string name);
    [DllImport("kernel32.dll",ExactSpelling=true)]
    static extern IntPtr GetProcAddress(IntPtr h,string name);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern ushort RegisterClass(ref WC wc);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern IntPtr CreateWindowEx(uint ex,string cls,string title,uint style,int x,int y,int width,int height,
        IntPtr parent,IntPtr menu,IntPtr instance,IntPtr param);
    [DllImport("user32.dll")]
    public static extern bool DestroyWindow(IntPtr h);
    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")]
    public static extern int GetWindowRgnBox(IntPtr h,out Rect r);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    public static extern IntPtr GetProp(IntPtr h,string name);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    public static extern IntPtr RemoveProp(IntPtr h,string name);
    public static Rect Outer(IntPtr h) {
        if (!GetWindowRect(h,out Rect r)) throw new InvalidOperationException("Missing test window");
        return r;
    }
    public static int Cut(IntPtr h) {
        return GetWindowRgnBox(h,out Rect r)==2 ? r.Top : 0;
    }
    public static int Owner(IntPtr h) {
        GetWindowThreadProcessId(h,out uint id);
        return (int)id;
    }
    public static IntPtr Example(string cls,IntPtr parent) {
        var wc=new WC {name=cls,instance=GetModuleHandle(null),brush=(IntPtr)6,
            proc=GetProcAddress(GetModuleHandle("user32.dll"),"DefWindowProcW")};
        if(wc.proc==IntPtr.Zero || RegisterClass(ref wc)==0)
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        bool top = parent == IntPtr.Zero;
        var h=CreateWindowEx(0,cls,"NullShell test",top?0x10CF0000u:0x50000000u,
            top?90:0,top?70:0,450,top?320:48,parent,IntPtr.Zero,wc.instance,IntPtr.Zero);
        if(h==IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return h;
    }
    [DllImport("user32.dll")]
    public static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")]
    public static extern bool ShowWindowAsync(IntPtr hwnd,int cmd);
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
    # Do not enter the test form's system menu loop on a lone Alt release.
    $f.KeyPreview = $true
    $f.Add_KeyUp({
        param($sender, $e)
        if ($e.KeyCode -eq [Windows.Forms.Keys]::Menu) { $e.Handled = $true }
    })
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

function Report-Step([string]$Step) {
    Write-Host $Step
    $Step | Add-Content (Join-Path $root 'dist/tiling-checks.txt')
}
function Wait-For([string]$Step,[scriptblock]$Check) {
    Report-Step "Check $Step"
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    do {
        [Windows.Forms.Application]::DoEvents()
        if (& $Check) { Report-Step "PASS $Step"; return }
        Start-Sleep -Milliseconds 8
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Timed out at $Step"
}

function Select-Fixture($Form) {
    $Form.Activate()
    $null = [Fixture]::SetForegroundWindow($Form.Handle)
    Wait-For 'fixture focus' { [Fixture]::GetForegroundWindow() -eq $Form.Handle }
}

function Pump([int]$Milliseconds) {
    $until = [DateTime]::UtcNow.AddMilliseconds($Milliseconds)
    do { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5 } while ([DateTime]::UtcNow -lt $until)
}

function Invoke-Chord($Form, [byte]$Key) {
    Select-Fixture $Form
    try {
        [Fixture]::Key(0x11,0,0,0)
        [Fixture]::Key(0x12,0,0,0)
        [Fixture]::Key($Key,0,0,0)
    } finally {
        [Fixture]::Key($Key,0,2,0)
        [Fixture]::Key(0x12,0,2,0)
        [Fixture]::Key(0x11,0,2,0)
    }
}

function Invoke-Drag($Form,[int]$X,[int]$Y,[int]$TX,[int]$TY,[switch]$Right,[switch]$Gap,[switch]$Cancel) {
    Report-Step "Drag right=$Right gap=$Gap cancel=$Cancel"
    Select-Fixture $Form
    $down = if ($Right) { 8 } else { 2 }
    $up = if ($Right) { 16 } else { 4 }
    [Windows.Forms.Cursor]::Position = [Drawing.Point]::new($X,$Y)
    Pump 70
    if ([Windows.Forms.Cursor]::Position -ne [Drawing.Point]::new($X,$Y) -or [Fixture]::GetForegroundWindow() -ne $Form.Handle) {
        throw 'Runner input desktop unavailable'
    }
    try {
        if (!$Gap) { [Fixture]::Key(0x12,0,0,0) }
        Pump 60
        [Fixture]::Button($down,0,0,0,0)
        Report-Step "Button down"
        Pump 70
        [Windows.Forms.Cursor]::Position = [Drawing.Point]::new($TX,$TY)
        Pump 100
        if ($Cancel) {
            [Fixture]::Key(0x12,0,2,0)
            try { [Fixture]::Key(0x1b,0,0,0); Pump 90 }
            finally { [Fixture]::Key(0x1b,0,2,0) }
        }
    } finally {
        [Fixture]::Button($up,0,0,0,0)
        Report-Step "Button up"
        if (!$Gap) { [Fixture]::Key(0x12,0,2,0) }
    }
    Pump 100
}

function Save-Fixtures($Windows, $Name = 'tiling') {
    # Form.Bounds can lead the composed pixels by one or more frames.
    # Invalidate the full client after the job has finished resizing all forms.
    Pump 180
    foreach ($f in $Windows) { $f.Refresh() }
    Pump 100
    $null = [Fixture]::DwmFlush()
    Pump 70
    $frames = @($Windows | ForEach-Object { [Fixture]::Frame($_.Handle) })
    if ($Name -eq 'master' -and ($frames[0].Width -lt $area.Width*0.56 -or
        [Math]::Abs($frames[1].Left-$frames[0].Right-8) -gt 2)) { throw 'Stale master frame' }
    if ($Name -eq 'frameless' -and ($frames[0].Left -ne 8 -or
        [Math]::Abs($frames[1].Left-$frames[0].Right-8) -gt 2 -or
        [Math]::Abs($frames[2].Top-$frames[1].Bottom-8) -gt 2)) { throw 'Unexpected unframed window positions' }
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
        $image.Save((Join-Path $root "dist\preview\$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    } finally { $canvas.Dispose(); $image.Dispose() }
}

function Test-Ribbon {
    $h = [Fixture]::Example('CabinetWClass',[IntPtr]::Zero)
    $controller = $null
    try {
        if (![Fixture]::SetProp($h,'NullShell.TestFixture',[IntPtr]1)) { throw 'Cannot tag ribbon fixture' }
        $originalRect = [Fixture]::Outer($h)
        $controller = Start-Process -FilePath $exe -ArgumentList "--test-windows $PID" -PassThru
        Wait-For 'tile native test frame' { [Fixture]::Frame($h).Width -ge $area.Width-20 }
        $null = [Fixture]::SetForegroundWindow($h)
        Wait-For 'focus native test frame' { [Fixture]::GetForegroundWindow() -eq $h }
        $style = [Fixture]::Style($h)
        [Fixture]::Command($controller.Id,$true,143)
        Pump 180
        if ([Fixture]::Style($h) -ne $style -or [Fixture]::Cut($h) -ne 0) { throw 'A frame without a ribbon changed' }
        $null = [Fixture]::Example('UIRibbonCommandBarDock',$h)
        [Fixture]::Command($controller.Id,$true,143)
        Wait-For 'separate ribbon title with original styles' {
            [Fixture]::Cut($h) -gt 0 -and [Fixture]::Style($h) -eq $style -and
            [Math]::Abs([Fixture]::Outer($h).Top + [Fixture]::Cut($h) - $area.Top - 8) -le 2
        }
        $cut = [Fixture]::Cut($h)
        $other = New-Fixture 5
        Wait-For 'ribbon resizes' { [Fixture]::Outer($h).Width -lt $area.Width*0.65 }
        $null = [Fixture]::SetForegroundWindow($h)
        Wait-For 'focus before swap' { [Fixture]::GetForegroundWindow() -eq $h }
        [Fixture]::Command($controller.Id,$true,110)
        Wait-For 'move clipped window across divider' {
            [Fixture]::Outer($h).Left -gt $area.Width*0.4 -and [Fixture]::Cut($h) -eq $cut
        }
        [Fixture]::Command($controller.Id,$true,117)
        Wait-For 'clipped window follows horizontal split' {
            [Math]::Abs([Fixture]::Outer($h).Top + $cut - [Fixture]::Frame($other.Handle).Bottom - 8) -le 2
        }
        [Fixture]::Command($controller.Id,$true,143)
        Wait-For 'toggle restores unclipped caption' { [Fixture]::Cut($h) -eq 0 -and [Fixture]::Style($h) -eq $style }
        [Fixture]::Command($controller.Id,$true,143)
        Wait-For 'second ribbon toggle' { [Fixture]::Cut($h) -eq $cut }
        [Fixture]::Command($controller.Id,$true,102)
        Wait-For 'pause restores region and position' {
            [Fixture]::Cut($h) -eq 0 -and [Fixture]::Outer($h).Equals($originalRect) -and
            [Fixture]::GetProp($h,'NullShell.RibbonClip.v1') -eq [IntPtr]::Zero
        }
        Write-Host "::notice::PASS simulated ribbon, title offset $cut px, swap, resize and restore"
    } finally {
        if ($controller) {
            if (!$controller.HasExited) {
                [Fixture]::Command($controller.Id,$false,8)
                Wait-For 'ribbon controller exit' { $controller.HasExited }
            }
            $controller.Dispose()
        }
        $null = [Fixture]::DestroyWindow($h)
    }
}

# Probe only the newly opened, empty test folder. Never capture Explorer,
# enumerate files, close a pre-existing folder, or stop an Explorer process.
function Test-HostedExplorer {
    if ([Fixture]::GetShellWindow() -eq [IntPtr]::Zero) {
        Write-Host '::notice::SKIP Explorer, no interactive shell on this runner'
        return
    }
    $path = (New-Item -ItemType Directory -Path (Join-Path $root ('dist/Empty-' + [guid]::NewGuid()))).FullName
    $folder = $null
    $controller = $null
    $tagged = $false
    try {
        $shell = New-Object -ComObject Shell.Application
        $old = @($shell.Windows() | ForEach-Object { $_.HWND })
        $shell.Explore($path)
        for ($i=0; $i -lt 40 -and !$folder; $i++) {
            Pump 100
            foreach ($window in $shell.Windows()) {
                if ($window.HWND -and $window.HWND -notin $old -and $window.LocationURL -and
                    ([Uri]$window.LocationURL).LocalPath -eq $path) {
                    $folder = $window
                    break
                }
            }
        }
        if (!$folder) {
            Write-Host '::notice::SKIP Explorer, no new test folder HWND'
            return
        }
        $h = [IntPtr]$folder.HWND
        $shellPid = [Fixture]::Owner($h)
        if ($shellPid -le 0 -or (Get-Process -Id $shellPid).ProcessName -ne 'explorer' -or $h -eq [Fixture]::GetShellWindow()) {
            throw 'Unexpected test folder owner'
        }
        $null = [Fixture]::ShowWindowAsync($h,9)
        Pump 400
        $tagged = [Fixture]::SetProp($h,'NullShell.TestFixture',[IntPtr]1)
        if (!$tagged) { throw 'Cannot mark temporary Explorer window' }
        $controller = Start-Process -FilePath $exe -ArgumentList "--test-windows $shellPid" -PassThru
        Wait-For 'hosted Explorer tile' { [Fixture]::Frame($h).Width -ge $area.Width-20 }
        $null = [Fixture]::SetForegroundWindow($h)
        Wait-For 'focus hosted Explorer folder' { [Fixture]::GetForegroundWindow() -eq $h }
        $style = [Fixture]::Style($h) -band 0xC40000
        $before = [Fixture]::Cut($h)
        [Fixture]::Command($controller.Id,$true,143)
        Pump 400
        if (([Fixture]::Style($h) -band 0xC40000) -ne $style) { throw 'Explorer lost its native styles' }
        $cut = [Fixture]::GetProp($h,'NullShell.RibbonClip.v1').ToInt32()
        if ($cut -gt 0) {
            if ([Fixture]::Cut($h) -ne $cut) { throw 'Incorrect Explorer clip' }
            [Fixture]::Command($controller.Id,$true,143)
            Wait-For 'Explorer clip restored' { [Fixture]::Cut($h) -eq $before }
            Write-Host "::notice::PASS hosted Explorer, reversible clip $cut px"
        } else {
            if ([Fixture]::Cut($h) -ne $before) { throw 'Unexpected change to Explorer region' }
            Write-Host '::notice::PASS hosted Explorer, no separable ribbon, original frame preserved'
        }
    } finally {
        if ($controller) {
            if (!$controller.HasExited) {
                [Fixture]::Command($controller.Id,$false,8)
                Wait-For 'close Explorer controller' { $controller.HasExited }
            }
            $controller.Dispose()
        }
        if ($tagged) { $null = [Fixture]::RemoveProp($h,'NullShell.TestFixture') }
        if ($folder -and ([Uri]$folder.LocationURL).LocalPath -eq $path) { $folder.Quit() }
    }
}

$app = $null
try {
    $defaults = Get-Content (Join-Path $root 'config/default.toml') -Raw
    $defaults.Replace('decorations_toggle = false','decorations_toggle = true') | Set-Content (Join-Path $profileDir 'config.toml') -Encoding utf8NoBOM
    $untagged = New-Fixture 4 $false
    $a = New-Fixture 1
    Write-Host "::notice::Opening fixture controller"
    $app = Start-Process -FilePath $exe -ArgumentList "--test-windows $PID" -PassThru
    Wait-For 'initial layout' { [Fixture]::Frame($a.Handle).Width -ge $area.Width-20 }
    $b = New-Fixture 2
    Wait-For 'insert second window' {
        $left = [Fixture]::Frame($a.Handle)
        $right = [Fixture]::Frame($b.Handle)
        [Math]::Abs($right.Left-$left.Right-8) -le 2 -and [Math]::Abs($left.Width-$right.Width) -le 2
    }
    Select-Fixture $b
    # Directly invoke the registered preselection command.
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
    # Exercise real Windows input only in the isolated hosted runner with
    # a tagged foreground form. Always release the synthetic modifier/buttons.
    $original = $c.Bounds
    $leftBefore = $a.Bounds
    Invoke-Chord $c 0x56
    Wait-For 'Ctrl+Alt+V changes existing divider' { $c.Top -eq $b.Top -and $c.Left -gt $b.Left }
    Invoke-Chord $c 0x42
    Wait-For 'Ctrl+Alt+B restores existing divider' { $c.Bounds.Equals($original) }
    [Fixture]::Command($app.Id,$true,118)
    Wait-For 'resize left ancestor' { $a.Width -lt $leftBefore.Width-25 -and $c.Left -lt $original.Left-25 }
    [Fixture]::Command($app.Id,$true,130)
    Wait-For 'undo left resize' { $c.Bounds.Equals($original) }
    [Fixture]::Command($app.Id,$true,137)
    Wait-For 'save layout' { Test-Path (Join-Path $profileDir 'layout-1.txt') }
    [Fixture]::Command($app.Id,$true,132)
    Wait-For 'master and stack' { $a.Width -gt $leftBefore.Width+60 -and $b.Left -eq $c.Left }
    Save-Fixtures @($a,$b,$c) 'master'
    [Fixture]::Command($app.Id,$true,133)
    Wait-For 'grid' { $c.Width -gt $area.Width-30 -and $a.Top -eq $b.Top }
    Save-Fixtures @($a,$b,$c) 'grid'
    [Fixture]::Command($app.Id,$true,134)
    Wait-For 'spiral' { $c.Bounds.Equals($original) }
    [Fixture]::Command($app.Id,$true,128)
    Wait-For 'mirror' { $c.Left -lt $a.Left }
    [Fixture]::Command($app.Id,$true,127)
    Wait-For 'rotate' { $a.Width -gt $area.Width-30 }
    [Fixture]::Command($app.Id,$true,140)
    Wait-For 'load layout' { $c.Bounds.Equals($original) -and $a.Bounds.Equals($leftBefore) }
    [Fixture]::Command($app.Id,$true,136)
    Wait-For 'floating desktop' { $c.Bounds.Equals($initial[3]) -and $a.Bounds.Equals($initial[1]) }
    Select-Fixture $c
    [Fixture]::Command($app.Id,$true,136)
    Wait-For 'retile desktop' { $c.Bounds.Equals($original) }
    [Fixture]::Command($app.Id,$true,135)
    Wait-For 'monocle' { $c.Width -ge $area.Width -and $c.Height -ge $area.Height }
    [Fixture]::Command($app.Id,$true,135)
    Wait-For 'exit monocle' { $c.Bounds.Equals($original) }
    Select-Fixture $c
    $cx = [int]($c.Left + $c.Width * 0.5)
    $cy = [int]($c.Top + $c.Height * 0.5)
    $ax = [int]($a.Left + $a.Width * 0.5)
    $ay = [int]($a.Top + $a.Height * 0.5)
    Invoke-Drag $c $cx $cy $ax $ay
    Wait-For 'Alt left mouse centre swap' { $c.Bounds.Equals($leftBefore) }
    [Fixture]::Command($app.Id,$true,130)
    Wait-For 'undo drag' { $c.Bounds.Equals($original) }
    Invoke-Drag $c $cx $cy ($cx-48) $cy -Right
    Wait-For 'Alt right mouse resize' { $c.Left -lt $original.Left-40 }
    [Fixture]::Command($app.Id,$true,130)
    Wait-For 'undo mouse resize' { $c.Bounds.Equals($original) }
    $gapY = [Fixture]::Frame($c.Handle).Top - 4
    Invoke-Drag $c $cx $gapY $cx ($gapY-44) -Gap
    Wait-For 'shared gap resize' { $c.Top -lt $original.Top-40 }
    [Fixture]::Command($app.Id,$true,130)
    Wait-For 'undo gap resize' { $c.Bounds.Equals($original) }
    Invoke-Drag $c $cx $cy $ax ($a.Top+60)
    Wait-For 'drop above left window' { $c.Top -lt $a.Top -and $c.Left -eq $a.Left }
    [Fixture]::Command($app.Id,$true,130)
    Wait-For 'undo edge drop' { $c.Bounds.Equals($original) }
    Pump 550
    Invoke-Drag $c $cx $cy $ax $ay -Cancel
    if (!$c.Bounds.Equals($original)) { throw 'Esc failed to cancel drag' }
    Pump 550
    Select-Fixture $c
    [Windows.Forms.Cursor]::Position = [Drawing.Point]::new($cx,$cy)
    try {
        [Fixture]::Key(0x12,0,0,0)
        Pump 60
        foreach ($click in 1..2) {
            [Fixture]::Button(2,0,0,0,0)
            [Fixture]::Button(4,0,0,0,0)
            Pump 50
        }
    } finally {
        [Fixture]::Key(0x12,0,2,0)
    }
    Wait-For 'Alt double click' { $c.Width -ge $area.Width -and $c.Height -ge $area.Height }
    [Fixture]::Command($app.Id,$true,135)
    Wait-For 'restore after double click' { $c.Bounds.Equals($original) }
    Select-Fixture $c
    foreach ($form in @($a,$b,$c)) {
        Select-Fixture $form
        [Fixture]::Command($app.Id,$true,143)
        Wait-For 'standard caption off' { ([Fixture]::Style($form.Handle) -band 0xC40000) -eq 0 }
        Pump 120
    }
    # Swap while stripped, then check geometry and undo before restoring styles.
    Select-Fixture $c
    [Fixture]::Command($app.Id,$true,108)
    Wait-For 'frameless swap' { $c.Top -lt $b.Top }
    Save-Fixtures @($a,$c,$b) 'frameless'
    [Fixture]::Command($app.Id,$true,130)
    Wait-For 'frameless undo' { $c.Top -gt $b.Top }
    foreach ($form in @($a,$b,$c)) {
        Select-Fixture $form
        [Fixture]::Command($app.Id,$true,143)
        Wait-For 'standard caption restored' { ([Fixture]::Style($form.Handle) -band 0xC40000) -eq 0xC40000 }
        Pump 120
    }
    Wait-For 'restored geometry' { $c.Bounds.Equals($original) -and $a.Bounds.Equals($leftBefore) }
    Select-Fixture $c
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

Test-Ribbon
Test-HostedExplorer
