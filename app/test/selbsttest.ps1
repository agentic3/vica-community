# VICA Testversion: Selbsttest der Ablaeufe ohne echte Maus.
# Drueckt die Tasten per SendInput und zieht Auswahlen per PostMessage an die VICA-Overlays.
# Aufruf: powershell -ExecutionPolicy Bypass -File selbsttest.ps1 -Schritt screenshot|markieren|markieren-maus|markieren-esc|video|verwerfen|abbrechen|postfach|tasten
# tasten: oeffnet die Einstellungen, nimmt fuer den Screenshot eine neue Taste auf (erst zwei verbotene, dann Strg+Umschalt+F9,
#   dann Druck), entfernt sie mit Entf, setzt auf Standard zurueck und schliesst das Fenster mitten in einer Eingabe.
#   Prueft dabei Einstellungsdatei, Protokoll und ob die Tasten ausloesen. Mit -Ausgabe: Fotos nur vom Einstellungsfenster.
#   Nur mit einer Test-Instanz mit eigenem LOCALAPPDATA starten: Der Schritt aendert die Tasten in der Einstellungsdatei.
# markieren: Alt+Q, Bereich, Pfeil, Farbe aus der Palette, Rechteck, Linie + Strg+Z, zwei Texte (einer mit AltGr+Q = @), Enter.
#   Strg+Z, AltGr und Esc gehen per SendInput an das Vordergrundfenster: nur wenn das ein VICA-Fenster ist, sonst Abbruch.
#   Prueft danach das neueste *_markiert.png im Postfach (VICA_POSTFACH) auf Farben an bekannten Stellen.
param([Parameter(Mandatory = $true)][string]$Schritt, [int]$Sekunden = 5, [string]$Ton = "mit", [string]$Bereich = "1120,630,2720,1530", [string]$Ausgabe = "")
$B = @($Bereich -split "[,; ]+" | ForEach-Object { [int]$_ })

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Vica {
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr l);
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint flags);
  public static IntPtr Root(IntPtr h) { return GetAncestor(h, 2); }
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  public static uint ForegroundPid() { uint p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit, Size=40)] struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KEYBDINPUT ki; [FieldOffset(8)] public MOUSEINPUT mi; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  public static IntPtr WinAt(int x, int y) { var p = new POINT(); p.X = x; p.Y = y; return WindowFromPoint(p); }
  public static uint PidAt(int x, int y) { uint pid; GetWindowThreadProcessId(WinAt(x, y), out pid); return pid; }
  // Echte Maus (Bildschirmkoordinaten des Hauptmonitors): flags 2 = links runter, 4 = links hoch, 0 = nur bewegen
  public static void Mouse(int x, int y, uint flags) {
    int sw = GetSystemMetrics(0), sh = GetSystemMetrics(1);
    var i = new INPUT(); i.type = 0;
    i.mi.dx = (int)Math.Round(x * 65535.0 / (sw - 1)); i.mi.dy = (int)Math.Round(y * 65535.0 / (sh - 1));
    i.mi.flags = flags | 0x8001u;
    SendInput(1, new INPUT[] { i }, Marshal.SizeOf(typeof(INPUT)));
  }
  public static List<IntPtr> Overlays(uint pid) {
    var list = new List<IntPtr>();
    EnumWindows((h, l) => {
      var sb = new StringBuilder(64); GetClassName(h, sb, 64); uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && sb.ToString() == "VicaOverlay" && IsWindowVisible(h)) list.Add(h);
      return true; }, IntPtr.Zero);
    return list;
  }
  static INPUT K(ushort vk, bool up) { var i = new INPUT(); i.type = 1; i.ki.vk = vk; i.ki.flags = up ? 2u : 0u; return i; }
  public static void Keys(ushort[] mods, ushort key) {
    var l = new List<INPUT>();
    foreach (var m in mods) l.Add(K(m, false));
    l.Add(K(key, false)); l.Add(K(key, true));
    for (int i = mods.Length - 1; i >= 0; i--) l.Add(K(mods[i], true));
    SendInput((uint)l.Count, l.ToArray(), Marshal.SizeOf(typeof(INPUT)));
  }
  public static IntPtr XY(int x, int y) { return (IntPtr)(((y & 0xFFFF) << 16) | (x & 0xFFFF)); }
}
"@
[void][Vica]::SetProcessDpiAwarenessContext([IntPtr]-4)
$VK_MENU = 0x12; $VK_SHIFT = 0x10; $VK_CONTROL = 0x11
$p = Get-Process vica -ErrorAction Stop | Select-Object -First 1

function Overlays { @([Vica]::Overlays([uint32]$p.Id)) }
function Rect($h) { $r = New-Object Vica+RECT; [void][Vica]::GetWindowRect($h, [ref]$r); $r }
function Drag($h, $x1, $y1, $x2, $y2) {
  [void][Vica]::PostMessage($h, 0x201, [IntPtr]1, [Vica]::XY($x1, $y1))
  for ($i = 1; $i -le 10; $i++) {
    $x = [int]($x1 + ($x2 - $x1) * $i / 10); $y = [int]($y1 + ($y2 - $y1) * $i / 10)
    [void][Vica]::PostMessage($h, 0x200, [IntPtr]1, [Vica]::XY($x, $y)); Start-Sleep -Milliseconds 30
  }
  [void][Vica]::PostMessage($h, 0x202, [IntPtr]0, [Vica]::XY($x2, $y2))
}
function Click($h, $x, $y) {
  [void][Vica]::PostMessage($h, 0x201, [IntPtr]1, [Vica]::XY($x, $y))
  [void][Vica]::PostMessage($h, 0x202, [IntPtr]0, [Vica]::XY($x, $y))
}
# Das groesste Overlay ist das Monitor-Overlay, kleine sind Pillen
function Big { Overlays | Sort-Object { $r = Rect $_; - (($r.R - $r.L) * ($r.B - $r.T)) } | Select-Object -First 1 }
function Pills { Overlays | Where-Object { $r = Rect $_; ($r.R - $r.L) -lt 800 } }

switch ($Schritt) {
  "screenshot" {
    [Vica]::Keys(@($VK_MENU), 0x31); Start-Sleep -Milliseconds 600
    $o = Big; if (-not $o) { "kein Overlay"; break }
    $r = Rect $o; "Overlay {0}x{1}" -f ($r.R - $r.L), ($r.B - $r.T)
    Drag $o 600 400 1400 900; Start-Sleep -Milliseconds 1200
  }
  "abbrechen" {
    [Vica]::Keys(@($VK_MENU), 0x32); Start-Sleep -Milliseconds 600
    "Overlays offen: $(@(Overlays).Count)"
    [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 400
    "nach Esc offen: $(@(Overlays).Count)"
  }
  { $_ -in "video", "verwerfen" } {
    [Vica]::Keys(@($VK_MENU), 0x32); Start-Sleep -Milliseconds 600
    $o = Big; if (-not $o) { "kein Overlay"; break }
    Drag $o $B[0] $B[1] $B[2] $B[3]; Start-Sleep -Milliseconds 500
    "Countdown, Overlays: $(@(Overlays).Count)"
    Start-Sleep -Seconds 3
    "Aufnahme, Fenster: $(@(Overlays).Count)"
    Start-Sleep -Seconds $Sekunden
    if ($Schritt -eq "verwerfen") {
      $pill = Pills | Select-Object -First 1; $r = Rect $pill
      Click $pill (($r.R - $r.L) - 30) (($r.B - $r.T) / 2); Start-Sleep -Milliseconds 800
      "nach Papierkorb offen: $(@(Overlays).Count)"
    } else {
      [Vica]::Keys(@($VK_MENU), 0x32); Start-Sleep -Milliseconds 700
      $ask = Pills | Select-Object -First 1
      if ($Ton -eq "warten") { "warte auf Zeitablauf"; Start-Sleep -Seconds 7 }
      else {
        $r = Rect $ask; $w = $r.R - $r.L; $hh = $r.B - $r.T
        $x = if ($Ton -eq "mit") { [int]($w * 0.25) } else { [int]($w * 0.75) }
        Click $ask $x ([int]($hh / 2)); "Ton-Frage beantwortet: $Ton"
      }
      Start-Sleep -Seconds 3
    }
  }
  "postfach" { [Vica]::Keys(@($VK_MENU), 0x57); Start-Sleep -Milliseconds 1500 }
  "tasten" {
    $datei = Join-Path $env:LOCALAPPDATA "VICA\einstellungen.json"
    $log = Join-Path $env:LOCALAPPDATA "VICA\vica.log"
    function Gespeichert($id) { if (Test-Path $datei) { $t = (Get-Content $datei -Raw -Encoding UTF8 | ConvertFrom-Json).tasten; if ($t) { $t.$id } } }
    # Nur Zeilen zaehlen, die seit der letzten Marke geschrieben wurden
    function LogZeilen { if (Test-Path $log) { @(Get-Content $log).Count } else { 0 } }
    $ab = LogZeilen
    function ImLog($text) { [bool](Get-Content $log -Encoding UTF8 | Select-Object -Skip $ab | Select-String -SimpleMatch $text -Quiet) }
    function Pruef($name, $ok) { "{0} {1}" -f $(if ($ok) { "ok    " } else { "FEHLER" }), $name }
    $w = [IntPtr]::Zero
    # Fenstertitel ab 0.1.8: sichtbarer Name VICA, deutsch "Einstellungen", englisch "Settings"
    function Fenster {
      foreach ($titel in "VICA Einstellungen", "VICA Settings") {
        $h = [Vica]::FindWindow([NullString]::Value, $titel)
        if ($h -ne [IntPtr]::Zero) { return $h }
      }
      [IntPtr]::Zero
    }
    function Vorne { [Vica]::ForegroundPid() -eq [uint32]$p.Id }
    function NachVorn {
      if (Vorne) { return $true }
      [void][Vica]::SetForegroundWindow($w); Start-Sleep -Milliseconds 300
      if (Vorne) { return $true }
      # Windows verweigert den Wechsel aus dem Hintergrund: echter Klick auf die Titelleiste, aber nur, wenn dort das Einstellungsfenster liegt
      $t = Rect $w; $f = [Vica]::GetDpiForWindow($w) / 96.0
      $tx = [int]($t.L + 200 * $f); $ty = [int]($t.T + 14 * $f)
      if ([Vica]::Root([Vica]::WinAt($tx, $ty)) -eq $w) { [Vica]::Mouse($tx, $ty, 0); Start-Sleep -Milliseconds 80; [Vica]::Mouse($tx, $ty, 2); [Vica]::Mouse($tx, $ty, 4); Start-Sleep -Milliseconds 300 }
      Vorne
    }
    # Tasten nur schicken, wenn ein VICA-Fenster vorne ist: Sonst landen sie in einem fremden Programm.
    function Taste($mods, $vk) { if (NachVorn) { [Vica]::Keys($mods, $vk); Start-Sleep -Milliseconds 500; $true } else { "FEHLER VICA nicht vorne, Taste nicht geschickt"; $false } }
    # Einstellungen neu oeffnen (nur ein neu geoeffnetes Fenster holt VICA sicher nach vorn) und die Eingabe fuer die
    # erste Taste starten: echter Klick in die Kopfzeile gibt dem WebView den Tastaturfokus, Tab, Tab, Enter.
    function EingabeStarten {
      $x = [int]($r.L + 300 * $s); $y = [int]($r.T + 62 * $s)
      [Vica]::Mouse($x, $y, 0); Start-Sleep -Milliseconds 100
      if ([Vica]::Root([Vica]::WinAt($x, $y)) -ne $w) { return $false }
      [Vica]::Mouse($x, $y, 2); [Vica]::Mouse($x, $y, 4); Start-Sleep -Milliseconds 300
      [void](Taste @() 0x09); [void](Taste @() 0x09); [void](Taste @() 0x0D)
      # Nur weiter, wenn VICA die Eingabe wirklich begonnen hat: Sonst wuerden die Testtasten echte Aufnahmen ausloesen.
      ImLog "Tasten abgemeldet"
    }
    # Ohne Hilfsprogramm: Ein gestartetes ffmpeg nimmt dem Fenster kurz den Fokus, und VICA bricht dann die Eingabe ab.
    Add-Type -AssemblyName System.Drawing
    function FensterFoto($name) {
      if (-not $Ausgabe) { return }
      New-Item -ItemType Directory -Force $Ausgabe | Out-Null
      $bild = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
      $g = [System.Drawing.Graphics]::FromImage($bild); $g.CopyFromScreen($r.L, $r.T, 0, 0, $bild.Size); $g.Dispose()
      $bild.Save((Join-Path $Ausgabe "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png); $bild.Dispose()
    }

    $alt = Fenster
    if ($alt -ne [IntPtr]::Zero) { [void][Vica]::PostMessage($alt, 0x10, [IntPtr]0, [IntPtr]0); Start-Sleep -Milliseconds 800 }
    & $p.Path; Start-Sleep -Seconds 3      # zweiter Start oeffnet die Einstellungen
    $w = Fenster
    if ($w -eq [IntPtr]::Zero) { "FEHLER kein Einstellungsfenster"; break }
    if (-not (NachVorn)) { "FEHLER Einstellungen nicht vorne"; break }
    $r = Rect $w; $s = [Vica]::GetDpiForWindow($w) / 96.0
    if (-not (EingabeStarten)) { "FEHLER Eingabe nicht begonnen (Fenster verdeckt oder ohne Fokus), Abbruch"; break }
    Pruef "Eingabe meldet die Tasten ab" $true
    FensterFoto "tasten-1-eingabe"
    [void](Taste @($VK_MENU) 0x32)
    Pruef "Alt+2 abgelehnt (gehoert zum Video)" (ImLog "Taste abgelehnt: Alt+2 geh")
    Pruef "Alt+2 startet waehrend der Eingabe kein Video" (@(Overlays).Count -eq 0)
    [void](Taste @($VK_CONTROL, $VK_MENU) 0x51)
    Pruef "Strg+Alt+Q abgelehnt (AltGr schreibt @)" (ImLog "Strg+Alt+Q ist AltGr+Q")
    FensterFoto "tasten-2-abgelehnt"
    [void](Taste @($VK_CONTROL, $VK_SHIFT) 0x78)
    Pruef "Strg+Umschalt+F9 gespeichert" ((Gespeichert "screenshot") -eq "ctrl+shift+f9")
    Pruef "Strg+Umschalt+F9 angemeldet" (ImLog "Taste Strg+Umschalt+F9 (Screenshot) angemeldet")
    FensterFoto "tasten-3-neu"
    [void](Taste @($VK_CONTROL, $VK_SHIFT) 0x78); Start-Sleep -Milliseconds 400
    Pruef "Strg+Umschalt+F9 oeffnet den Screenshot" (@(Overlays).Count -ge 1)
    [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 500
    Pruef "Esc schliesst das Overlay" (@(Overlays).Count -eq 0)
    if (Taste @($VK_MENU) 0x31) { Pruef "Alt+1 loest nichts mehr aus" (@(Overlays).Count -eq 0) }

    # Druck-Taste mit Strg (Druck allein haelt oft ein anderes Programm, etwa Greenshot). Solange die Kombination
    # nicht angemeldet ist, legt Windows beim Druecken ein Bild in die Zwischenablage. Darum nur, wenn die
    # Zwischenablage leer ist oder Text haelt (der wird zurueckgelegt).
    Add-Type -AssemblyName System.Windows.Forms
    $zw = [System.Windows.Forms.Clipboard]::GetDataObject()
    $formate = if ($zw) { @($zw.GetFormats()) } else { @() }
    $text = if ($formate.Count -and [System.Windows.Forms.Clipboard]::ContainsText()) { [System.Windows.Forms.Clipboard]::GetText() } else { $null }
    $inEingabe = $false
    if ($formate.Count -eq 0 -or $text) {
      [void](Taste @() 0x0D); [void](Taste @($VK_CONTROL) 0x2C)
      if ($text) { [System.Windows.Forms.Clipboard]::SetText($text) } else { [System.Windows.Forms.Clipboard]::Clear() }
      if ((Gespeichert "screenshot") -eq "ctrl+printscreen") {
        Pruef "Strg+Druck gespeichert und angemeldet" (ImLog "Taste Strg+Druck (Screenshot) angemeldet")
        [void](Taste @($VK_CONTROL) 0x2C); Start-Sleep -Milliseconds 400
        Pruef "Strg+Druck oeffnet den Screenshot" (@(Overlays).Count -ge 1)
        [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 500
      } else {
        # Die Eingabe bleibt nach einer Ablehnung offen
        $inEingabe = $true
        Pruef "Strg+Druck kommt an, ist hier aber von einem anderen Programm belegt" (ImLog "Taste abgelehnt: Strg+Druck ist von einem anderen Programm belegt")
      }
    } else { "uebersprungen: Druck-Taste (Zwischenablage haelt etwas anderes als Text)" }

    # Entf entfernt die Taste; der Fokus steht weiter auf der ersten Taste
    if (-not $inEingabe) { [void](Taste @() 0x0D) }
    [void](Taste @() 0x2E)
    Pruef "Entf entfernt die Taste" (ImLog "Taste fuer Screenshot entfernt")
    Pruef "Entfernt: leerer Eintrag gespeichert" ((Get-Content $datei -Raw) -match '"screenshot":\s*""')
    FensterFoto "tasten-4-keine"

    # Fuenfmal Tab fuehrt von der ersten Taste auf "Standardtasten"
    for ($i = 0; $i -lt 5; $i++) { [void](Taste @() 0x09) }
    [void](Taste @() 0x0D)
    Pruef "Standardtasten: Protokoll" (ImLog "Tasten zurueck auf Standard")
    Pruef "Standardtasten: Einstellungsdatei leer" (-not (Gespeichert "screenshot") -and -not ((Get-Content $datei -Raw) -match '"screenshot"'))
    [Vica]::Keys(@($VK_MENU), 0x31); Start-Sleep -Milliseconds 700
    Pruef "Alt+1 oeffnet wieder den Screenshot" (@(Overlays).Count -ge 1)
    [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 500
    if (NachVorn) { FensterFoto "tasten-5-standard"; [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 500 }
    Pruef "Esc schliesst die Einstellungen" ((Fenster) -eq [IntPtr]::Zero)

    # Schliesst das Fenster mitten in der Eingabe, muessen die Tasten wieder angemeldet sein
    $ab = LogZeilen
    & $p.Path; Start-Sleep -Seconds 3
    $w = Fenster
    if ($w -eq [IntPtr]::Zero -or -not (NachVorn)) { "FEHLER Einstellungen nicht wieder geoeffnet"; break }
    $r = Rect $w
    if (-not (EingabeStarten)) { "FEHLER zweite Eingabe nicht begonnen, Abbruch"; break }
    Pruef "Zweite Eingabe meldet die Tasten ab" $true
    [void][Vica]::PostMessage($w, 0x10, [IntPtr]0, [IntPtr]0); Start-Sleep -Milliseconds 1000
    Pruef "Schliessen waehrend der Eingabe meldet die Tasten wieder an" ((ImLog "Tasten wieder angemeldet") -and (ImLog "Taste Alt+1 (Screenshot) angemeldet"))
  }
  "markieren-maus" {
    # Mit echter Maus (SendInput): Klicks aktivieren das Overlay. Prueft, ob die Palette vorne bleibt.
    # Jeder Klick nur, wenn unter dem Zeiger ein VICA-Fenster liegt; danach steht der Zeiger wieder, wo er war.
    $box = $env:VICA_POSTFACH; if (-not $box) { "VICA_POSTFACH fehlt"; break }
    $alt = New-Object Vica+POINT; [void][Vica]::GetCursorPos([ref]$alt)
    [Vica]::Keys(@($VK_MENU), 0x51); Start-Sleep -Milliseconds 700
    $o = Big; if (-not $o) { "kein Overlay"; break }
    $or = Rect $o
    function Echt($x1, $y1, $x2, $y2) {
      $ax = $or.L + $x1; $ay = $or.T + $y1
      if ([Vica]::PidAt($ax, $ay) -ne [uint32]$p.Id) { "unter dem Zeiger kein VICA-Fenster, breche ab"; return $false }
      [Vica]::Mouse($ax, $ay, 0); Start-Sleep -Milliseconds 40; [Vica]::Mouse($ax, $ay, 2)
      for ($i = 1; $i -le 10; $i++) { [Vica]::Mouse($or.L + [int]($x1 + ($x2 - $x1) * $i / 10), $or.T + [int]($y1 + ($y2 - $y1) * $i / 10), 0); Start-Sleep -Milliseconds 25 }
      [Vica]::Mouse($or.L + $x2, $or.T + $y2, 4); Start-Sleep -Milliseconds 250; return $true
    }
    function PalVorne { $pr = Rect $pal; [Vica]::WinAt([int](($pr.L + $pr.R) / 2), [int](($pr.T + $pr.B) / 2)) -eq $pal }
    if (-not (Echt 600 400 1400 900)) { break }; Start-Sleep -Milliseconds 400
    $pal = Overlays | Where-Object { $r = Rect $_; ($r.R - $r.L) -gt 800 -and ($r.B - $r.T) -lt 300 } | Select-Object -First 1
    if (-not $pal) { "keine Palette"; break }
    "Palette vorne nach der Auswahl: $(PalVorne)"
    [void][Vica]::PostMessage($o, 0x100, [IntPtr]0x34, [IntPtr]0); Start-Sleep -Milliseconds 80
    if (-not (Echt 700 500 1000 700)) { break }
    "Palette vorne nach der ersten Form: $(PalVorne)"
    if (-not (Echt 700 750 1000 850)) { break }
    "Palette vorne nach der zweiten Form: $(PalVorne)"
    # Klick in die Palette (Farbe Schwarz, die sechste) mit echter Maus, dann dritte Form
    $pr = Rect $pal; $s = [Vica]::GetDpiForWindow($pal) / 96.0
    $kx = [math]::Ceiling(12 * $s) + [math]::Round(6 * $s) + [math]::Max(1, [math]::Round($s))
    $bx = $pr.L + [int]($kx + [math]::Round((242 + 28 * 5) * $s)); $by = [int](($pr.T + $pr.B) / 2)
    if ([Vica]::PidAt($bx, $by) -eq [uint32]$p.Id) { [Vica]::Mouse($bx, $by, 0); Start-Sleep -Milliseconds 40; [Vica]::Mouse($bx, $by, 2); [Vica]::Mouse($bx, $by, 4); Start-Sleep -Milliseconds 200 }
    if (-not (Echt 1100 500 1300 700)) { break }
    "Palette vorne nach Klick in die Palette und dritter Form: $(PalVorne)"
    "Overlays offen: $(@(Overlays).Count)"
    # Echte Enter-Taste, wenn VICA vorne ist (sonst ginge sie an ein anderes Programm)
    if ([Vica]::ForegroundPid() -eq [uint32]$p.Id) { [Vica]::Keys(@(), 0x0D); "Enter per Tastatur" } else { "Vordergrund ist nicht VICA, Enter per Nachricht"; [void][Vica]::PostMessage($o, 0x100, [IntPtr]0x0D, [IntPtr]0) }
    Start-Sleep -Milliseconds 400
    "nach Enter offen: $(@(Overlays).Count) (die Meldung 'Kopiert - gespeichert' zaehlt mit)"
    Start-Sleep -Seconds 4
    "4 s spaeter offen: $(@(Overlays).Count)"
    $neu = Get-ChildItem $box -Recurse -Filter *_markiert.png | Sort-Object LastWriteTime | Select-Object -Last 1
    Add-Type -AssemblyName System.Drawing
    $bmp = [System.Drawing.Bitmap]::FromFile($neu.FullName); $c = $bmp.GetPixel(1200 - 600, 600 - 400); $bmp.Dispose()
    "dritte Form (Schwarz) bei 1200,600: #{0:x2}{1:x2}{2:x2} dunkel: {3}" -f $c.R, $c.G, $c.B, (($c.R + $c.G + $c.B) -lt 120)
    [Vica]::Mouse($alt.X, $alt.Y, 0)
  }
  "markieren-esc" {
    # Rechtsklick bricht nicht ab; Esc verwirft erst die laufende Form, dann das Markieren (keine Datei)
    $box = $env:VICA_POSTFACH; if (-not $box) { "VICA_POSTFACH fehlt"; break }
    $vorher = @(Get-ChildItem $box -Recurse -Filter *_markiert.png -ErrorAction SilentlyContinue).Count
    [Vica]::Keys(@($VK_MENU), 0x51); Start-Sleep -Milliseconds 700
    $o = Big; if (-not $o) { "kein Overlay"; break }
    Drag $o 600 400 1400 900; Start-Sleep -Milliseconds 700
    [void][Vica]::PostMessage($o, 0x100, [IntPtr]0x34, [IntPtr]0); Start-Sleep -Milliseconds 80
    # Mausrad eine Raste nach oben: Staerke eine Stufe dicker (VICA merkt sie sich auch beim Abbrechen)
    [void][Vica]::PostMessage($o, 0x20A, [IntPtr]0x00780000, [Vica]::XY(800, 600)); Start-Sleep -Milliseconds 80
    Drag $o 700 500 1000 700; Start-Sleep -Milliseconds 150
    [void][Vica]::PostMessage($o, 0x204, [IntPtr]2, [Vica]::XY(800, 600)); [void][Vica]::PostMessage($o, 0x205, [IntPtr]0, [Vica]::XY(800, 600)); Start-Sleep -Milliseconds 200
    "nach Rechtsklick offen: $(@(Overlays).Count)"
    # Form halb gezogen, Esc verwirft nur sie
    [void][Vica]::PostMessage($o, 0x201, [IntPtr]1, [Vica]::XY(900, 500)); [void][Vica]::PostMessage($o, 0x200, [IntPtr]1, [Vica]::XY(1100, 700)); Start-Sleep -Milliseconds 150
    [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 200
    "nach Esc mit laufender Form offen: $(@(Overlays).Count)"
    [void][Vica]::PostMessage($o, 0x202, [IntPtr]0, [Vica]::XY(1100, 700)); Start-Sleep -Milliseconds 100
    [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 400
    "nach zweitem Esc offen: $(@(Overlays).Count)"
    Start-Sleep -Milliseconds 800
    "neue Dateien: $(@(Get-ChildItem $box -Recurse -Filter *_markiert.png).Count - $vorher)"
  }
  "markieren" {
    $box = $env:VICA_POSTFACH; if (-not $box) { "VICA_POSTFACH fehlt (Test schreibt sonst ins echte Postfach)"; break }
    $vorher = @(Get-ChildItem $box -Recurse -Filter *_markiert.png -ErrorAction SilentlyContinue).Count
    [Vica]::Keys(@($VK_MENU), 0x51); Start-Sleep -Milliseconds 700
    $o = Big; if (-not $o) { "kein Overlay"; break }
    Drag $o 600 400 1400 900; Start-Sleep -Milliseconds 700
    $pal = Overlays | Where-Object { $r = Rect $_; ($r.R - $r.L) -gt 800 -and ($r.B - $r.T) -lt 300 } | Select-Object -First 1
    if (-not $pal) { "keine Palette"; break }
    $pr = Rect $pal; $pw = $pr.R - $pr.L; $ph = $pr.B - $pr.T; "Palette {0}x{1}" -f $pw, $ph
    function Key($vk) { [void][Vica]::PostMessage($o, 0x100, [IntPtr]$vk, [IntPtr]0); Start-Sleep -Milliseconds 80 }
    function Chars($t) { foreach ($c in $t.ToCharArray()) { [void][Vica]::PostMessage($o, 0x102, [IntPtr][int]$c, [IntPtr]0) }; Start-Sleep -Milliseconds 120 }
    function Vorne { [Vica]::ForegroundPid() -eq [uint32]$p.Id }
    # Farbfelder: Karte = Fenster minus Schattenrand ceil(12 s) minus Glasrand round(6 s) + round(s);
    # Mitte von Farbe i bei 242 + 28 i (logisch, ab Kartenkante)
    $s = [Vica]::GetDpiForWindow($pal) / 96.0
    $kx = [math]::Ceiling(12 * $s) + [math]::Round(6 * $s) + [math]::Max(1, [math]::Round($s))
    function FarbX($i) { [int]($kx + [math]::Round((242 + 28 * $i) * $s)) }
    "Skalierung $s, Rot bei x=$(FarbX 0), Blau bei x=$(FarbX 3)"
    # Pfeil (Taste 4) in Rot, dann Rechteck (Taste 3) in Blau aus der Palette
    Key 0x34; Click $pal (FarbX 0) ([int]($ph / 2)); Start-Sleep -Milliseconds 100
    Drag $o 700 500 1000 700; Start-Sleep -Milliseconds 150
    Key 0x33
    Click $pal (FarbX 3) ([int]($ph / 2)); Start-Sleep -Milliseconds 100
    Drag $o 650 450 900 600; Start-Sleep -Milliseconds 150
    # Linie, per Strg+Z wieder weg
    Key 0x32; Drag $o 1100 500 1300 500; Start-Sleep -Milliseconds 150
    if (-not (Vorne)) { "Vordergrund ist nicht VICA, breche ab"; [Vica]::Keys(@(), 0x1B); break }
    [Vica]::Keys(@($VK_CONTROL), 0x5A); Start-Sleep -Milliseconds 150
    # Text mit Ziffer als Tastendruck (schreibt die 1, wechselt das Werkzeug nicht), Esc uebernimmt
    Key 0x35; Click $o 700 780; Start-Sleep -Milliseconds 100; Chars "Test "; Key 0x31; Chars " ok"
    [Vica]::Keys(@(), 0x1B); Start-Sleep -Milliseconds 150
    # zweiter Text nur aus AltGr+Q: fehlt das @, faellt der Text weg (eine Form weniger)
    Click $o 1000 820; Start-Sleep -Milliseconds 100
    if (-not (Vorne)) { "Vordergrund ist nicht VICA, breche ab"; [Vica]::Keys(@(), 0x1B); break }
    [Vica]::Keys(@($VK_CONTROL, $VK_MENU), 0x51); Start-Sleep -Milliseconds 200
    "Overlays vor Enter: $(@(Overlays).Count)"
    Key 0x0D; Start-Sleep -Milliseconds 1500
    "Overlays nach Enter: $(@(Overlays).Count)"
    $neu = Get-ChildItem $box -Recurse -Filter *_markiert.png | Sort-Object LastWriteTime | Select-Object -Last 1
    if (@(Get-ChildItem $box -Recurse -Filter *_markiert.png).Count -le $vorher) { "keine neue Datei"; break }
    "Datei: $($neu.FullName.Substring($box.Length)) ($($neu.Length) Byte)"
    Add-Type -AssemblyName System.Drawing
    $bmp = [System.Drawing.Bitmap]::FromFile($neu.FullName)
    "Bild {0}x{1}" -f $bmp.Width, $bmp.Height
    function Farbe($x, $y) { $c = $bmp.GetPixel($x - 600, $y - 400); "#{0:x2}{1:x2}{2:x2}" -f $c.R, $c.G, $c.B }
    function Nah($hex, $soll) { $a = [Convert]::ToInt32($hex.Substring(1), 16); $b = [Convert]::ToInt32($soll, 16)
      ([math]::Abs((($a -shr 16) -band 255) - (($b -shr 16) -band 255)) + [math]::Abs((($a -shr 8) -band 255) - (($b -shr 8) -band 255)) + [math]::Abs(($a -band 255) - ($b -band 255))) -lt 60 }
    $pf = Farbe 925 650; $re = Farbe 650 525; $li = Farbe 1200 500
    "Pfeil-Schaft $pf rot: $(Nah $pf 'fe3104')"
    "Rechteck-Kante $re blau: $(Nah $re '2f80ff')"
    "Linie nach Strg+Z $li weg: $(-not (Nah $li '2f80ff'))"
    $bmp.Dispose()
  }
}

# Optik: Bildschirmfotos der Overlays (nur sinnvoll mit VICA_SICHTBAR=1)
function Foto($name) { & ffmpeg -v error -y -f gdigrab -i desktop -frames:v 1 (Join-Path $Ausgabe "$name.png") }
if ($Schritt -eq "optik") {
  New-Item -ItemType Directory -Force $Ausgabe | Out-Null
  [Vica]::Keys(@($VK_MENU), 0x31); Start-Sleep -Milliseconds 700
  $o = Big; [void][Vica]::PostMessage($o, 0x201, [IntPtr]1, [Vica]::XY(600, 400))
  for ($i = 1; $i -le 8; $i++) { [void][Vica]::PostMessage($o, 0x200, [IntPtr]1, [Vica]::XY(600 + 100 * $i, 400 + 60 * $i)); Start-Sleep -Milliseconds 30 }
  Start-Sleep -Milliseconds 300; Foto "1-screenshot-auswahl"
  [void][Vica]::PostMessage($o, 0x202, [IntPtr]0, [Vica]::XY(1400, 880)); Start-Sleep -Milliseconds 400; Foto "2-screenshot-bestaetigung"
  Start-Sleep -Seconds 2
  [Vica]::Keys(@($VK_MENU), 0x32); Start-Sleep -Milliseconds 700
  $o = Big; Drag $o 1120 630 2720 1530; Start-Sleep -Milliseconds 400; Foto "3-video-countdown"
  Start-Sleep -Seconds 4; Foto "4-video-aufnahme"
  Start-Sleep -Seconds 2
  [Vica]::Keys(@($VK_MENU), 0x32); Start-Sleep -Milliseconds 600; Foto "5-ton-frage"
  $ask = Pills | Select-Object -First 1; $r = Rect $ask; Click $ask ([int](($r.R - $r.L) * 0.25)) ([int](($r.B - $r.T) / 2))
  Start-Sleep -Milliseconds 400; Foto "6-fertig"
}
