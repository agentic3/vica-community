# VICA · The complete program

As of 26 December 2026 · Version 3.0.0 · Publisher agentic3 · Deutsch: `PROGRAMM.de.md`

VICA stands for Virtual Capture Assistant. Slogan: Less is more.


## 1. What VICA is

VICA is a small Windows program for captures. It sits in the tray next to the clock and waits for five capture shortcuts. A sixth one corrects selected text once you set it up.

- Screenshot of an area
- Annotated screenshot (arrows, text, redaction)
- Video of an area, with system sound and microphone
- Sound recording, system sound and microphone together
- Inbox: the folder where everything ends up
- Correction of selected text by AI (from 0.1.9, off by default)

For captures VICA needs no account and no cloud. All files stay on the computer. The one exception is the correction: it uses an AI and sends the selected text to the provider. It stays off until you set it up (section 8).

When idle it uses 2.5 MB of memory in a single process and no CPU time.

## 2. The shortcuts

| Shortcut | Action | Result |
|---|---|---|
| Alt+1 | Screenshot | PNG in the inbox, image on the clipboard |
| Alt+Q | Annotated screenshot | PNG `…_markiert.png` in the inbox, image on the clipboard |
| Alt+2 | Start and stop video | MP4 in the inbox |
| Alt+3 | Start and stop sound recording | M4A in the inbox |
| Alt+W | Open inbox | Explorer shows the current folder, the newest file is selected |
| Alt+A | Correct selected text | The selection is replaced with the corrected version. Only while the correction is on. |

These are the defaults. Each shortcut can be changed in the settings (section 9). The five capture actions are in the tray menu as well. The correction is not, because it needs a selection in the window in front.

## 3. Screenshot (Alt+1)

1. Press Alt+1. VICA captures all monitors at once. The image is frozen, so open menus stay visible.
2. The screen dims. Drag an area with the mouse.
3. Release. The area is saved as a PNG in the inbox and copied to the clipboard.

Esc or a right click cancels. The overlay is up about 0.1 seconds after the key press.

## 4. Annotate (Alt+Q)

Works like the screenshot, but the overlay stays. A palette appears below the area.

- Six tools, also on keys 1 to 6: brush, line, rectangle, arrow, text, redact.
- Redact puts an opaque dark rectangle over names or credentials.
- Six colours: red, yellow, green, blue, white, black.
- Three stroke widths, also on the mouse wheel. For text the wheel changes the font size.
- Undo with Ctrl+Z, redo with Ctrl+Y.
- Shift snaps line and arrow to 45 degrees and turns rectangle and redact into a square.
- For text, a click sets the cursor. Shift+Enter starts a new line. Esc or a click elsewhere commits the text.
- Enter or "Done" saves the image to the inbox and the clipboard.

VICA remembers tool, colour and width for next time.

## 5. Video (Alt+2)

1. Press Alt+2 and drag an area.
2. Countdown 3 · 2 · 1.
3. Recording runs. A red frame marks the area. Below it is a card with the time, "Discard" and "Stop". Only the user sees the frame and the card. They are not in the video.
4. Press Alt+2 again. Recording stops.
5. VICA asks: "With sound" or "Without sound". Enter or a click picks with sound, Esc without. With no answer, VICA adds the sound after 6 seconds.
6. The MP4 is built in the background and lands in the inbox. You can keep working right away.

**Sound in the video:** System sound (what the speakers play) and the microphone are always recorded. The question at the end only decides whether the sound goes into the file.

**Format:** MP4 with H.264 and AAC, 30 frames per second. The file starts playing immediately, also in browsers and messengers.

**Video quality** (setting):

| Level | Maximum resolution | Measured on a screen recording |
|---|---|---|
| Original (default) | 3840 × 2160, area 1 : 1 | 3.1 MB per minute |
| Full HD | 1920 × 1080 | 1.6 MB per minute |
| Compact | 1280 × 720 | 6.5 MB per minute |

A calm picture stays sharp and takes little space. Heavy motion is capped, at 4K to about 60 MB per minute. "Compact" is larger than "Original" here because small text needs more data to stay readable after scaling down.

## 6. Sound recording (Alt+3)

Alt+3 starts, Alt+3 stops. VICA records system sound and microphone together.

- A card at the bottom centre shows the time, two level meters (system and microphone), "Discard" and "Stop".
- Screenshots and videos keep working in the meantime.
- Result: M4A (AAC, 128 kbit/s, 48 kHz, stereo) in the inbox.
- If VICA is closed during a recording, it saves the sound first.

**Volume:** VICA records system sound independently of the Windows volume slider. The recording has normal volume even when the computer is turned down.

## 7. Inbox

The inbox is a normal folder. Default: `Pictures\Postfach`. The location is free to choose.

VICA creates folders inside it. There are three options:

| New folder per | Layout | Example |
|---|---|---|
| Day (default) | `YYYY-MM\YYYY-MM-DD` | `2026-12\2026-12-25` |
| Week | `YYYY-KWnn` | `2026-KW52` |
| Month | `YYYY-MM` | `2026-12` |

File names carry date, time and type: `2026-12-25_14-30-05_screenshot.png`. The types are `screenshot`, `markiert` (annotated), `video` and `audio`.

Alt+W opens the current folder. The newest file is selected. From there you can copy, drag or share it.

The split: the clipboard is for copying right away, the inbox is for collecting. That is why screenshots also go to the clipboard, videos and sound recordings do not. A video finishes in the background and should not overwrite what you copied in the meantime.

## 8. Correction (Alt+A)

From 0.1.9. Off by default.

1. Select text in a program.
2. Press Alt+A. A card at the mouse pointer says "Correcting …".
3. VICA replaces the selection with the corrected version. The card reports "Corrected".

A dropdown in the settings decides what the shortcut does:

| Mode | What happens |
|---|---|
| Spelling only (default) | Spelling, punctuation, capitalisation. Grammar, wording and sentence structure stay. |
| Spelling and grammar | Grammar as well. Nothing is rewritten. |
| Custom command | Rewrites the text: following a command you write yourself or a language profile as an `.md` file (at most 60,000 characters). |

**Setup:** Settings, area "Correction", "Set up correction". Three steps: choose the provider, paste the API key, choose the model and test with a sample sentence. Then turn it on. You can choose Anthropic (default, model Claude Haiku 5.5), OpenAI, OpenRouter, Ollama on your own computer (no key) or a custom service that is addressed like OpenAI. Online providers need your own API key. Its account pays the cost, with Anthropic an estimated 20 cents per 1,000 corrections. With Ollama the text stays on your computer and costs nothing.

**What leaves the computer:** Only the selected text, and only when the shortcut is pressed. Without activation VICA sends nothing, and Alt+A is not registered. The key is kept in the Windows Credential Manager, never in a file and never in the log. The log records only lengths, mode and status, never the text.

**Sequence:** VICA saves the clipboard, copies the selection, sends it to the provider, pastes the answer and puts the old clipboard content back. The new text does not appear in the Windows clipboard history.

**Safeguards:**

- At most 12,000 characters per selection, about three pages. Longer text is rejected, not shortened.
- If the answer differs strongly in length while correcting, VICA pastes nothing.
- If the text has no errors, it stays unchanged. The card reports "No mistakes found".
- If the service answers with an error, the text stays as it was.
- Terminal windows are excluded.

## 9. Settings

The window opens from the tray menu or by starting VICA a second time. Every change applies immediately, without a restart. From 0.1.9 it is a dark glass card with five areas: General, Shortcuts, Inbox, Video, Correction.

| Setting | What it does |
|---|---|
| Start with Windows | VICA starts at sign-in and waits in the tray. |
| Language | German or English. With no choice made, VICA follows the Windows language. |
| Shortcuts | Change, remove or reset the shortcuts. |
| Inbox | Choose the location. New folder per day, week or month. |
| Overlay dimming | How much the screen dims while selecting (20 to 85 %, default 55 %). |
| Video quality | Original, Full HD or Compact. |
| Correction | Set up, turn on and off, choose the mode, change or remove the key. |

**Language (from 0.1.8):** Tray menu, cards, palette and settings are available in German and English. With no choice made, a German Windows gives German, any other Windows gives English. Switching applies immediately. Only a running sound card keeps its language until it is stopped. File names in the inbox and the log file are the same in both languages. The installer offers German and English at start.

**Changing shortcuts:** Click a shortcut, then press the new combination. Esc cancels. Delete removes the shortcut, the action stays in the tray menu. "Default shortcuts" resets them.

Rules for shortcuts:

- Letters, digits, F1 to F24 and Print Screen (shown as PrtSc) are possible.
- Letters and digits need Alt or Ctrl+Shift.
- F keys and Print Screen also work alone.
- Blocked: Alt+F4, the Windows key and combinations that type a character (AltGr+Q is @ on a German keyboard).
- A combination belongs to one action only.
- If another program holds the combination, VICA rejects it. The old shortcut stays.

Settings are stored in `%LOCALAPPDATA%\VICA\einstellungen.json`. The log file `vica.log` is next to it.

## 10. Installation and requirements

- Windows 11, 64 bit. Tested on Windows 11 25H2.
- For video: a graphics card with an H.264 encoder (NVIDIA, AMD or Intel).
- Installer: `VICA_3.0.0_x64-setup.exe`, about 3 MB. It needs no admin rights and installs for the current user to `%LOCALAPPDATA%\VICA\`.
- Uninstalling removes the program. Settings and log stay.
- VICA does not take over settings from versions before 3.0.0. They were kept in a different folder.
- Local builds are unsigned and may trigger a Windows warning. There is currently no official installer.
- There is no update function. Install a new version over the old one.

## 11. Technology

**Structure:** A thin Tauri shell (Tauri 2.11.5) provides tray, single instance, global shortcuts, autostart and the settings window. Everything else is native Rust: overlays, capture, encoding, sound.

**Why:** A browser window (WebView2) costs more than 100 MB when idle. VICA therefore keeps none open. The settings window is the only WebView. It is created when opened and destroyed when closed.

| Part | File | Job |
|---|---|---|
| Shell | `src/main.rs` | Tray, registering shortcuts, autostart, settings window |
| Shortcuts | `src/tasten.rs` | Rules and conversion of key combinations |
| Control | `src/capture/ui.rs` | Flows and overlay windows in their own thread |
| Windows | `src/capture/layered.rs` | Native overlay windows, excluded from every capture |
| Glass | `src/capture/glass.rs` | Glass cards, drawn in software |
| Screenshot | `src/capture/shot.rs` | Still image of all monitors, PNG, clipboard |
| Annotate | `src/capture/markup.rs`, `palette.rs` | Shapes and palette |
| Video | `src/capture/video/` | Screen via the graphics card, crop, H.264, MP4 |
| Sound | `src/capture/audio.rs`, `audiorec.rs` | System sound and microphone, mixing, AAC |
| Inbox | `src/capture/postfach.rs` | Folders and file names |
| Settings | `src/capture/config.rs`, `dist/einstellungen.html` | Storage, window |
| Language | `src/capture/sprache.rs` | German and English |
| Correction | `src/capture/korrektur.rs` | Sequence, request via WinHTTP, key storage |

**Video chain:** Windows.Graphics.Capture delivers the picture via the graphics card. VICA crops there, scales down if needed and encodes with the hardware encoder of the card that drives the monitor. Sound is placed by timestamp, gaps are filled with silence. At the end VICA joins picture and sound without re-encoding the picture.

**Measured:**

| Measurement | Value |
|---|---|
| Idle | 2.5 MB private memory, one process, no CPU time |
| After closing the settings | 6.6 MB private memory, no further process |
| After several captures | about 14 MB private memory |
| Overlay after key press | 79 to 112 ms |
| Drawing step while annotating | 0.3 ms on average |
| Load during a sound recording | 4.5 % of one core |
| Size of the EXE | about 11 MB |

## 12. Build and test

```
cd app
cargo build --release
cargo test --release
```

The EXE is then in `target\release\vica.exe`. The installer is built by `scripts\installer-build.ps1` via the Tauri CLI. Details are in `app\README.md` (German).

The versions of Tauri, `windows` and `cpal` are pinned in [Cargo.toml](Cargo.toml).

Code comments, identifiers and the log file are in German.

## 13. Limits of the test version

- Tested on one monitor only. Multiple monitors are built in but untested.
- No video without a hardware H.264 encoder. There is no software fallback.
- Sound always comes from the default device. Switching devices during a recording is not handled.
- In a Remote Desktop session no system sound arrived.
- If VICA is closed during a video, the video is lost. A sound recording is saved.
- Shapes cannot be moved after drawing, only undone.
- No warning for very large videos.
- File names in the inbox are German in both languages (`_markiert`), and the folder is still called `Postfach`.
- Technical error details on the cards stay German, even with the English interface.
- The window has no "follow Windows" option. Once a language is chosen, it stays.
- Correction: not yet tried with a real key. It was checked against a mock of the service. Quality, speed and cost are open.
- Correction: plain text is pasted. Formatting inside the selection is lost.
- Correction: OpenAI, OpenRouter, Ollama and custom services were only checked against a mock, not against the real services. It does not work in programs that use Ctrl+C or Ctrl+V differently. Word, Outlook and browsers are untested.
- The transparent margin around the settings window takes clicks.

## 14. Versions

| Version | Date | New |
|---|---|---|
| 0.1.0 | 18 Oct 2026 | Tray, screenshot, video with sound question, inbox |
| 0.1.1 | 18 Oct 2026 | Shortcuts Alt+1, Alt+2, Alt+W, settings, autostart |
| 0.1.2 | 19 Oct 2026 | Glass look, inbox location selectable, lion icon |
| 0.1.3 | 25 Oct 2026 | Sound recording with Alt+3 |
| 0.1.4 | 7 Nov 2026 | System sound independent of the Windows volume |
| 0.1.5 | 8 Nov 2026 | Sharper videos, video quality setting, first installer |
| 0.1.6 | 3 Dec 2026 | Annotate with Alt+Q, folder per day, week or month |
| 0.1.7 | 20 Dec 2026 | Shortcuts configurable |
| 0.1.8 | 25 Dec 2026 | Language German and English, new name VICA |
| 0.1.9 | 25 Dec 2026 | Correction of selected text with Alt+A, settings as a glass card, VA mark as icon |
| 0.1.10 | 25 Dec 2026 | Provider of the correction selectable, VA mark in the tray |
| 3.0.0 | 26 Dec 2026 | Program file, data folder, installer and autostart entry are called VICA; logo in the installer |
