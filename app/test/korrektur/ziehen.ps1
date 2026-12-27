# Zieht das Einstellungsfenster der Test-Instanz mit echter Maus an der Kopfzeile und prueft, ob es sich bewegt.
# Klickt nur, wenn unter dem Zeiger ein Fenster der Test-Instanz liegt. Setzt den Zeiger danach zurueck.
param([Parameter(Mandatory = $true)][int]$ProzessId, [int]$Dx = 120, [int]$Dy = 60)
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Z {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit, Size=40)] struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public MOUSEINPUT mi; }
  public static void Knopf(uint flags) { var i = new INPUT(); i.type = 0; i.mi.flags = flags; SendInput(1, new INPUT[] { i }, Marshal.SizeOf(typeof(INPUT))); }
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint flags);
  // Der Inhalt gehoert zum WebView2-Prozess: das oberste Fenster zaehlt
  public static uint PidAt(int x, int y) { var p = new POINT(); p.X = x; p.Y = y; uint pid; GetWindowThreadProcessId(GetAncestor(WindowFromPoint(p), 2), out pid); return pid; }
  public static IntPtr Finde(uint pid) {
    IntPtr g = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var sb = new StringBuilder(256); GetWindowText(h, sb, 256);
      if (p == pid && IsWindowVisible(h) && sb.ToString().StartsWith("VICA ")) { g = h; return false; } return true; }, IntPtr.Zero);
    return g;
  }
}
"@
[void][Z]::SetProcessDpiAwarenessContext([IntPtr]-4)
$h = [Z]::Finde([uint32]$ProzessId); if ($h -eq [IntPtr]::Zero) { "kein Fenster"; exit 2 }
$a = New-Object Z+RECT; [void][Z]::GetWindowRect($h, [ref]$a)
$alt = New-Object Z+POINT; [void][Z]::GetCursorPos([ref]$alt)
$x = $a.L + [int](($a.R - $a.L) * 0.5); $y = $a.T + [int](($a.B - $a.T) * 0.09)
if ([Z]::PidAt($x, $y) -ne [uint32]$ProzessId) { "ABBRUCH: an der Kopfzeile liegt ein anderes Fenster"; exit 3 }
[void][Z]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 120
[Z]::Knopf(2); Start-Sleep -Milliseconds 150
for ($i = 1; $i -le 12; $i++) { [void][Z]::SetCursorPos($x + [int]($Dx * $i / 12), $y + [int]($Dy * $i / 12)); Start-Sleep -Milliseconds 25 }
Start-Sleep -Milliseconds 150; [Z]::Knopf(4); Start-Sleep -Milliseconds 250
$b = New-Object Z+RECT; [void][Z]::GetWindowRect($h, [ref]$b)
"vorher {0},{1} nachher {2},{3} verschoben um {4},{5}" -f $a.L, $a.T, $b.L, $b.T, ($b.L - $a.L), ($b.T - $a.T)
[void][Z]::SetCursorPos($alt.X, $alt.Y)
