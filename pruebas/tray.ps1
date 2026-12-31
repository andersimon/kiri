# What a window script asks Windows about the kiri it opened (`tray.mjs`): its windows and processes, what Explorer would
# tell it about the icon, and ending the session. It reads and writes only to the process it is given.
param(
    [Parameter(Mandatory)][int]$id,
    [Parameter(Mandatory)][string]$do,
    [long]$w = 0,
    [long]$l = 0,
    [long]$message = 0,
    [string]$file = '',
    [string]$text = ''
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    delegate bool Each(IntPtr window, IntPtr all);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr all);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int room);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect place);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern uint RegisterWindowMessage(string name);
    [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetMenuString(IntPtr menu, uint item, StringBuilder text, int room, uint how);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Which { public uint size; public IntPtr window; public uint id; public Guid guid; }
    [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref Which icon, out Rect place);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] public struct Data {
        public uint size; public IntPtr window; public uint id; public uint flags; public uint callback; public IntPtr icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string tip;
        public uint state; public uint mask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string info;
        public uint version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string title;
        public uint flagsOfInfo; public Guid guid; public IntPtr balloon;
    }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern bool Shell_NotifyIconW(uint what, ref Data data);

    public class One { public IntPtr Window; public string Kind; public bool Visible; }
    public static List<One> Of(int process) {
        var found = new List<One>();
        EnumWindows(delegate (IntPtr window, IntPtr all) {
            int whose;
            GetWindowThreadProcessId(window, out whose);
            if (whose == process) {
                var kind = new StringBuilder(256);
                GetClassName(window, kind, kind.Capacity);
                found.Add(new One { Window = window, Kind = kind.ToString(), Visible = IsWindowVisible(window) });
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
'@

function Find-Window($kind) {
    $one = [Win]::Of($id) | Where-Object { $_.Kind -eq $kind } | Select-Object -First 1
    if (-not $one) { throw "no window of kind $kind" }
    return $one.Window
}
function Get-Which {
    $which = New-Object Win+Which
    $which.size = [System.Runtime.InteropServices.Marshal]::SizeOf($which)
    $which.window = Find-Window 'kiri.tray'
    $which.id = 1
    return $which
}
function Remove-Icon {
    $data = New-Object Win+Data
    $data.size = [System.Runtime.InteropServices.Marshal]::SizeOf($data)
    $data.window = Find-Window 'kiri.tray'
    $data.id = 1
    return [Win]::Shell_NotifyIconW(2, [ref]$data)
}

switch ($do) {
    # The window kiri is seen in, the small one of the icon, and the one `CloseMainWindow` would ask.
    'windows' {
        $all = [Win]::Of($id)
        $main = $all | Where-Object { $_.Kind -eq 'Zed::Window' } | Select-Object -First 1
        $tray = $all | Where-Object { $_.Kind -eq 'kiri.tray' } | Select-Object -First 1
        $asked = (Get-Process -Id $id).MainWindowHandle
        "main=$([bool]$main.Visible) tray=$([bool]$tray.Visible) asked=$(if ($asked -eq $tray.Window) { 'tray' } elseif ($asked -eq $main.Window) { 'main' } else { 'none' })"
    }
    'place' {
        $window = Find-Window 'Zed::Window'
        $at = New-Object Win+Rect
        [void][Win]::GetWindowRect($window, [ref]$at)
        "place=$($at.left),$($at.top),$($at.right),$($at.bottom) maximised=$([Win]::IsZoomed($window))"
    }
    'post' { [void][Win]::PostMessage((Find-Window 'kiri.tray'), [uint32]$message, [IntPtr]$w, [IntPtr]$l) }
    'icon' {
        $which = Get-Which
        $place = New-Object Win+Rect
        "icon=$([Win]::Shell_NotifyIconGetRect([ref]$which, [ref]$place) -eq 0)"
    }
    # As when Explorer starts again: the icon is gone, and every window is told that there is a taskbar.
    'explorer' {
        "taken=$(Remove-Icon)"
        $which = Get-Which
        $place = New-Object Win+Rect
        "then icon=$([Win]::Shell_NotifyIconGetRect([ref]$which, [ref]$place) -eq 0)"
        [void][Win]::PostMessage((Find-Window 'kiri.tray'), [Win]::RegisterWindowMessage('TaskbarCreated'), [IntPtr]::Zero, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 700
        "and back icon=$([Win]::Shell_NotifyIconGetRect([ref]$which, [ref]$place) -eq 0)"
    }
    # Opens the icon's menu as a right click would, reads it and closes it. It is on screen for a moment.
    'menu' {
        $tray = Find-Window 'kiri.tray'
        # WM_APP + 1 with WM_CONTEXTMENU, near the corner of the screen.
        [void][Win]::PostMessage($tray, 0x8001, [IntPtr](200 * 65536 + 200), [IntPtr]0x7b)
        $menu = [IntPtr]::Zero
        for ($n = 0; $n -lt 40 -and $menu -eq [IntPtr]::Zero; $n++) {
            Start-Sleep -Milliseconds 25
            $shown = [Win]::Of($id) | Where-Object { $_.Kind -eq '#32768' -and $_.Visible } | Select-Object -First 1
            # MN_GETHMENU
            if ($shown) { $menu = [Win]::SendMessage($shown.Window, 0x1e1, [IntPtr]::Zero, [IntPtr]::Zero) }
        }
        # Held open for as long as said, over several of the times kiri brings its icon up to date.
        Start-Sleep -Milliseconds $w
        if ($menu -ne [IntPtr]::Zero) {
            $items = for ($n = 0; $n -lt [Win]::GetMenuItemCount($menu); $n++) {
                $label = New-Object System.Text.StringBuilder 128
                [void][Win]::GetMenuString($menu, $n, $label, 128, 0x400)
                if ($label.Length) { $label.ToString() } else { '-' }
            }
            "menu=$($items -join '/')"
        } else { 'menu=none' }
        # WM_CANCELMODE
        [void][Win]::PostMessage($tray, 0x1f, [IntPtr]::Zero, [IntPtr]::Zero)
    }
    # Every process this one has opened, and what those have, written down to be looked for later.
    'tree' {
        $all = @(Get-CimInstance Win32_Process)
        $found = @($all | Where-Object { $_.ProcessId -eq $id })
        for ($n = 0; $n -lt $found.Count; $n++) {
            $parent = $found[$n]
            $found += @($all | Where-Object { $_.ParentProcessId -eq $parent.ProcessId -and $_.CreationDate -ge $parent.CreationDate })
        }
        $kept = @($found | Select-Object -Skip 1 | ForEach-Object { @{ id = [int]$_.ProcessId; born = "$($_.CreationDate.Ticks)"; name = $_.Name; run = "$($_.CommandLine)" } })
        [IO.File]::WriteAllText($file, (ConvertTo-Json -InputObject $kept -Compress))
        ($kept | ForEach-Object { $_.name }) -join ' '
    }
    'alive' {
        $kept = Get-Content -Raw $file | ConvertFrom-Json
        $all = @(Get-CimInstance Win32_Process)
        $still = foreach ($one in $kept) {
            $now = $all | Where-Object { $_.ProcessId -eq $one.id }
            if ($now -and "$($now.CreationDate.Ticks)" -eq $one.born) { $one.name }
        }
        "alive=$($still -join ' ')"
    }
    # As Windows Terminal does while its window is minimised: the window each of those consoles is known by, which is
    # never seen, stops counting as visible. Only that of the processes written down is touched.
    'background' {
        $hidden = 0
        $kept = Get-Content -Raw $file | ConvertFrom-Json
        foreach ($one in $kept | Where-Object { $_.run -like "*$text*" }) {
            foreach ($window in [Win]::Of($one.id) | Where-Object { $_.Kind -eq 'PseudoConsoleWindow' -and $_.Visible }) {
                [void][Win]::ShowWindow($window.Window, 0)
                $hidden++
            }
        }
        Start-Sleep -Milliseconds 500
        "hidden=$hidden"
    }
    # Which of those written down, among the ones whose command line says that, still run; and ending them.
    { $_ -in 'left', 'sweep' } {
        $kept = Get-Content -Raw $file | ConvertFrom-Json
        $all = @(Get-CimInstance Win32_Process)
        $still = foreach ($one in $kept | Where-Object { $_.run -like "*$text*" }) {
            $now = $all | Where-Object { $_.ProcessId -eq $one.id }
            if ($now -and "$($now.CreationDate.Ticks)" -eq $one.born) {
                if ($do -eq 'sweep') { Stop-Process -Id $one.id -Force -ErrorAction SilentlyContinue }
                $one.name
            }
        }
        "$do=$($still -join ' ')" -replace '^sweep=', 'left='
    }
    'cpu' {
        $before = (Get-Process -Id $id).TotalProcessorTime.TotalMilliseconds
        Start-Sleep -Milliseconds $w
        "cpu=$([int]((Get-Process -Id $id).TotalProcessorTime.TotalMilliseconds - $before))"
    }
    # Windows ending the session, told to this kiri alone.
    'shutdown' {
        $platform = Find-Window 'Zed::PlatformWindow'
        # WM_QUERYENDSESSION, then WM_ENDSESSION.
        [void][Win]::SendMessage($platform, 0x11, [IntPtr]::Zero, [IntPtr]::Zero)
        [void][Win]::SendMessage($platform, 0x16, [IntPtr]1, [IntPtr]::Zero)
    }
    default { throw "unknown: $do" }
}
