# Focus-free UI test for Session Restore & Unsaved Buffer Persistence.
# Usage: pwsh tests/ui/session.ps1 [-Exe target\release\Notepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\Notepad.exe'))
. "$PSScriptRoot\lib.ps1"

$Dir = Join-Path $env:TEMP ("renotepad-session-ui-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $Dir | Out-Null
$SavedFile = Join-Path $Dir 'edited.txt'
$CleanFile = Join-Path $Dir 'clean.txt'
$CliFile = Join-Path $Dir 'extra.txt'
[IO.File]::WriteAllText($SavedFile, "original disk content`r`nline 2`r`n")
[IO.File]::WriteAllText($CleanFile, "clean file content`r`n")
[IO.File]::WriteAllText($CliFile, "cli extra file`r`n")

$Key = $TestKey
$script:failed = $false
$p = $null
try {
  # 1. Start fresh: type in Untitled tab, open & edit SavedFile, open CleanFile.
  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'Notepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  $e0 = [Q]::VisibleEdit($main)
  Type-Text $e0 "unsaved scratch buffer`r`nsecond line"
  [Q]::SendMessageW($e0, 0xB1, [IntPtr]7, [IntPtr]7) | Out-Null

  # Open SavedFile via CLI? No, start SavedFile/CleanFile from tab 2/3 or open via WM_DROPFILES?
  # Instead launch first with SavedFile, add Untitled + CleanFile? Better: open SavedFile via New-Tab?
  # Close initial, or use File > Open? Let's start with SavedFile on command line, edit it, add Untitled tab.
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null
  Check 'closes silently with unsaved scratch' $p.HasExited $true

  # Reopen with no args: scratch tab + cursor restored.
  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'Notepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  $e0 = [Q]::VisibleEdit($main)
  Check 'untitled scratch restored' ((Text $e0) -replace "`r`n", '|') 'unsaved scratch buffer|second line'
  Check 'untitled cursor restored' (Sel $e0) '7-7'
  Check 'untitled title marked modified' (Title $main) '*Untitled - Notepad'

  # Add a second tab via CLI launch? First test opening SavedFile via a second launch with CLI arg!
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null

  $p = Start-Process $Exe -ArgumentList "`"$SavedFile`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'Notepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  Check 'CLI file opens alongside restored tab' ([Q]::CountEdits($main)) 2
  Check 'CLI tab is active' (Title $main) 'edited.txt - Notepad'
  $e1 = [Q]::VisibleEdit($main)
  Type-Text $e1 "UNSAVED HEADER`r`n"
  Check 'edited file marked modified' (Title $main) '*edited.txt - Notepad'

  # Close modified individual tab while >1 tabs open -> must prompt!
  Cmd $main 10 # IDM_CLOSE_TAB
  $ask = Wait-Top $p.Id 'NotepadDialog' 'Notepad'
  Check 'closing modified tab with multiple tabs prompts' ($ask -ne [IntPtr]::Zero) $true
  [Q]::PostMessageW($ask, $WM_COMMAND, [IntPtr]2, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 300 # Cancel
  Check 'cancel keeps modified tab' ([Q]::CountEdits($main)) 2

  # Close window silently -> disk file must NOT be overwritten!
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null
  Check 'window closes silently with modified file tab' $p.HasExited $true
  Check 'original file on disk untouched' ([IO.File]::ReadAllText($SavedFile)) "original disk content`r`nline 2`r`n"

  # Relaunch -> both tabs and unsaved edits return.
  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'Notepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  Check 'both tabs restored' ([Q]::CountEdits($main)) 2
  Check 'edited tab restored as active' (Title $main) '*edited.txt - Notepad'
  $e1 = [Q]::VisibleEdit($main)
  Check 'edited buffer content restored' ((Text $e1).StartsWith("UNSAVED HEADER`r`noriginal disk content")) $true

  # Switch to first tab and verify untitled scratch still intact.
  Cmd $main 12 # IDM_NEXT_TAB
  $e0 = [Q]::VisibleEdit($main)
  Check 'scratch buffer still intact' ((Text $e0) -replace "`r`n", '|') 'unsaved scratch buffer|second line'

  # Turn off Restore previous session -> session files removed and WM_CLOSE prompts.
  Cmd $main 66 # IDM_RESTORE_SESSION
  Check 'session.bin removed when disabled' (Test-Path (Join-Path $env:NOTEPAD_SESSION_DIR 'session.bin')) $false
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $ask = Wait-Top $p.Id 'NotepadDialog' 'Notepad'
  Check 'disabling restore brings back close prompt' ($ask -ne [IntPtr]::Zero) $true
  [Q]::PostMessageW($ask, $WM_COMMAND, [IntPtr]7, [IntPtr]::Zero) | Out-Null # Don't save
  $ask2 = Wait-Top $p.Id 'NotepadDialog' 'Notepad'
  if ($ask2 -ne [IntPtr]::Zero) { [Q]::PostMessageW($ask2, $WM_COMMAND, [IntPtr]7, [IntPtr]::Zero) | Out-Null }
  $p.WaitForExit(5000) | Out-Null
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $Key -Recurse -ErrorAction SilentlyContinue
  Remove-Item $env:NOTEPAD_SESSION_DIR -Recurse -ErrorAction SilentlyContinue
  Remove-Item $Dir -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
