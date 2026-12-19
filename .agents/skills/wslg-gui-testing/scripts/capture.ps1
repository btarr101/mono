param(
    [Parameter(Mandatory=$true)][string]$TitlePrefix,
    [string]$Keys = "",
    [Parameter(Mandatory=$true)][string]$OutFile,
    [int]$SettleMs = 400
)

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class WslgWin32 {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    public static IntPtr Find(string prefix) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) => {
            var sb = new StringBuilder(256);
            GetWindowText(hWnd, sb, 256);
            if (sb.ToString().StartsWith(prefix)) { found = hWnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@

$h = [WslgWin32]::Find($TitlePrefix)
if ($h -eq [IntPtr]::Zero) { throw "No window found starting with '$TitlePrefix'" }

if ($Keys.Length -gt 0) {
    [WslgWin32]::SetForegroundWindow($h) | Out-Null
    Start-Sleep -Milliseconds $SettleMs
    foreach ($part in $Keys.Split(';')) {
        if ($part.StartsWith('WAIT:')) {
            Start-Sleep -Milliseconds ([int]$part.Substring(5))
        } elseif ($part.Length -gt 0) {
            [System.Windows.Forms.SendKeys]::SendWait($part)
            Start-Sleep -Milliseconds 50
        }
    }
}

$r = New-Object WslgWin32+RECT
[WslgWin32]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.Right - $r.Left
$hh = $r.Bottom - $r.Top
Write-Output "window $($r.Left),$($r.Top),$($r.Right),$($r.Bottom) size ${w}x${hh}"

$bmp = New-Object System.Drawing.Bitmap $w, $hh
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size $w, $hh))
$bmp.Save($OutFile, [System.Drawing.Imaging.ImageFormat]::Bmp)
