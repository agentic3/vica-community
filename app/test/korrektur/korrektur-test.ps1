# Selbsttest der Korrektur: eigenes Fenster mit Textfeld, Text markieren, die Korrektur-Taste druecken, Ergebnis lesen.
# Tasten gehen nur raus, wenn das eigene Testfenster vorne ist. Die Zwischenablage wird vorher und nachher verglichen.
# Aufruf: powershell -ExecutionPolicy Bypass -File korrektur-test.ps1 -ProzessId <pid der Test-Instanz> -Faelle normal,teil,... [-Bilder <ordner>]
param([Parameter(Mandatory = $true)][int]$ProzessId, [Parameter(Mandatory = $true)][string[]]$Faelle, [string]$Bilder = "")
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class T {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool an);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit, Size=40)] struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KEYBDINPUT ki; }
  static INPUT K(ushort vk, bool up) { var i = new INPUT(); i.type = 1; i.ki.vk = vk; i.ki.flags = up ? 2u : 0u; return i; }
  public static void Keys(ushort[] mods, ushort key) {
    var l = new List<INPUT>();
    foreach (var m in mods) l.Add(K(m, false));
    l.Add(K(key, false)); l.Add(K(key, true));
    for (int i = mods.Length - 1; i >= 0; i--) l.Add(K(mods[i], true));
    SendInput((uint)l.Count, l.ToArray(), Marshal.SizeOf(typeof(INPUT)));
  }
  public static bool NachVorn(IntPtr h) {
    uint p; uint vorn = GetWindowThreadProcessId(GetForegroundWindow(), out p); uint ich = GetCurrentThreadId();
    if (vorn != ich) AttachThreadInput(ich, vorn, true);
    bool ok = SetForegroundWindow(h);
    if (vorn != ich) AttachThreadInput(ich, vorn, false);
    return ok;
  }
  public static List<IntPtr> Karten(uint pid) {
    var list = new List<IntPtr>();
    EnumWindows((h, l) => {
      var sb = new StringBuilder(64); GetClassName(h, sb, 64); uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && sb.ToString() == "VicaOverlay" && IsWindowVisible(h)) list.Add(h);
      return true; }, IntPtr.Zero);
    return list;
  }
}
"@
[void][T]::SetProcessDpiAwarenessContext([IntPtr]-4)
$Faelle = @($Faelle | ForEach-Object { $_ -split "[,; ]+" } | Where-Object { $_ })

function Zwischenablage {
  $d = [Windows.Forms.Clipboard]::GetDataObject()
  $f = if ($d) { ($d.GetFormats() | Sort-Object) -join "," } else { "" }
  $t = if ([Windows.Forms.Clipboard]::ContainsText()) { [Windows.Forms.Clipboard]::GetText() } else { "" }
  $h = [BitConverter]::ToString([Security.Cryptography.SHA1]::Create().ComputeHash([Text.Encoding]::UTF8.GetBytes($t))).Replace("-", "").Substring(0, 10)
  "{0} Formate, Text {1} Zeichen, Pruefsumme {2}" -f ($f -split "," | Where-Object { $_ }).Count, $t.Length, $h
}
function Warte([int]$ms) { $ende = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $ende) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 15 } }
function Karte([string]$name) {
  if (-not $Bilder) { return }
  $k = @([T]::Karten([uint32]$ProzessId)) | Select-Object -First 1
  if (-not $k) { return }
  $r = New-Object T+RECT; [void][T]::GetWindowRect($k, [ref]$r)
  $w = $r.R - $r.L; $h = $r.B - $r.T; if ($w -le 0 -or $h -le 0) { return }
  $bmp = New-Object Drawing.Bitmap($w, $h); $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($r.L, $r.T, 0, 0, (New-Object Drawing.Size($w, $h)))
  $bmp.Save((Join-Path $Bilder "$name.png"), [Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()
}

$NL = "`r`n"
$alle = @{
  normal    = @{ text = "Hallo zusammen,$NL$NL  das ist ein tesst ob wier morgn kommen  "; von = 0; laenge = -1 }
  teil      = @{ text = "Vorne bleibt. das ist ein tesst ob alles geht Hinten bleibt."; von = 14; laenge = 31 }
  richtig   = @{ text = "RICHTIG so bleibt es."; von = 0; laenge = -1 }
  ausufern  = @{ text = "AUSUFERN kurzer Satz."; von = 0; laenge = -1 }
  leer      = @{ text = "Hier ist nichts markiert."; von = 5; laenge = 0 }
  fehler401 = @{ text = "FEHLER401 bitte."; von = 0; laenge = -1 }
  ablehnen  = @{ text = "ABLEHNEN bitte."; von = 0; laenge = -1 }
  ueberlast = @{ text = "UEBERLASTET bitte."; von = 0; laenge = -1 }
  umschreiben = @{ text = "wier kommen morgn"; von = 0; laenge = -1 }
}

$form = New-Object Windows.Forms.Form
$form.Text = "VICA Korrektur-Test"; $form.Width = 720; $form.Height = 260; $form.StartPosition = "CenterScreen"; $form.TopMost = $true
$box = New-Object Windows.Forms.TextBox
$box.Multiline = $true; $box.Dock = "Fill"; $box.Font = New-Object Drawing.Font("Segoe UI", 12); $box.HideSelection = $false
$form.Controls.Add($box)
$form.Show(); Warte 300
"Zwischenablage vorher: $(Zwischenablage)"

foreach ($name in $Faelle) {
  $f = $alle[$name]; if (-not $f) { "[$name] unbekannt"; continue }
  $box.Text = $f.text
  if ($f.laenge -lt 0) { $box.SelectAll() } else { $box.Select($f.von, $f.laenge) }
  [void][T]::NachVorn($form.Handle); $form.Activate(); [void]$box.Focus(); Warte 250
  if ([T]::GetForegroundWindow() -ne $form.Handle) { "[$name] ABBRUCH: Testfenster ist nicht vorne, keine Taste gesendet"; continue }
  $vorher = $box.Text; $za = Zwischenablage
  [T]::Keys(@(0x12), 0x41)
  Warte 450; Karte "$name-1-arbeitet"
  $i = 0; while ($i -lt 60 -and $box.Text -eq $vorher) { Warte 100; $i++ }
  Warte 350; Karte "$name-2-ergebnis"
  Warte 1400
  $nachher = $box.Text
  $zb = Zwischenablage
  "[{0}] geaendert: {1} | Ergebnis: {2} | Zwischenablage wieder wie vorher: {3}" -f $name, ($nachher -ne $vorher), ($nachher -replace "`r", "<CR>" -replace "`n", "<LF>"), ($za -eq $zb)
  if ($za -ne $zb) { "    vorher  $za"; "    nachher $zb" }
}
"Zwischenablage nachher: $(Zwischenablage)"
$form.Close()
