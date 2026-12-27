# Fotografiert das Einstellungsfenster der Test-Instanz vom echten Bildschirm (zeigt, was hinter dem Glas liegt).
# Aufruf: powershell -File foto.ps1 -ProzessId <pid> -Datei <png> [-Rand 24]
param([Parameter(Mandatory = $true)][int]$ProzessId, [Parameter(Mandatory = $true)][string]$Datei, [int]$Rand = 0)
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Fenster {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  public static IntPtr Finde(uint pid, string titel) {
    IntPtr gefunden = IntPtr.Zero;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      var sb = new StringBuilder(256); GetWindowText(h, sb, 256);
      if (p == pid && IsWindowVisible(h) && sb.ToString() == titel) { gefunden = h; return false; }
      return true; }, IntPtr.Zero);
    return gefunden;
  }
  public static string Klasse(IntPtr h) { var sb = new StringBuilder(128); GetClassName(h, sb, 128); return sb.ToString(); }
}
"@
[void][Fenster]::SetProcessDpiAwarenessContext([IntPtr]-4)
$h = [Fenster]::Finde([uint32]$ProzessId, "VICA Einstellungen")
if ($h -eq [IntPtr]::Zero) { $h = [Fenster]::Finde([uint32]$ProzessId, "VICA Settings") }
if ($h -eq [IntPtr]::Zero) { "kein Fenster"; exit 2 }
$r = New-Object Fenster+RECT; [void][Fenster]::GetWindowRect($h, [ref]$r)
$vorne = [Fenster]::GetForegroundWindow() -eq $h
$w = $r.R - $r.L + 2 * $Rand; $hh = $r.B - $r.T + 2 * $Rand
$bmp = New-Object System.Drawing.Bitmap($w, $hh)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($r.L - $Rand, $r.T - $Rand, 0, 0, (New-Object System.Drawing.Size($w, $hh)))
$bmp.Save($Datei, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
"Fenster {0}x{1} bei {2},{3}, Klasse {4}, vorne: {5} -> {6}" -f ($r.R - $r.L), ($r.B - $r.T), $r.L, $r.T, [Fenster]::Klasse($h), $vorne, $Datei
