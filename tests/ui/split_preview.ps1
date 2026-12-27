# Focus-free UI test for Split-View Live Markdown Preview.
# Usage: pwsh tests/ui/split_preview.ps1 [-Exe target\release\Notepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\Notepad.exe'))
. "$PSScriptRoot\lib.ps1"
Add-Type -Name Kids -Namespace Z -MemberDefinition @'
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
delegate bool Cb(IntPtr h, IntPtr l);
public static IntPtr Preview(IntPtr main) {
  IntPtr f = IntPtr.Zero;
  EnumChildWindows(main, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64);
    if (c.ToString() == "RICHEDIT50W" && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) { f = h; return false; } return true; }, IntPtr.Zero);
  return f;
}
'@

$Dir = Join-Path $env:TEMP ("renotepad-split-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $Dir | Out-Null
$Md = Join-Path $Dir 'live.md'
[IO.File]::WriteAllText($Md, "# Initial Title`r`n`r`nHello world.`r`n")
function PreviewText($h) { $sb = New-Object Text.StringBuilder 4096; [Q]::SendMessageW($h, 0x0D, [IntPtr]4096, $sb) | Out-Null; $sb.ToString() }

$script:failed = $false
$p = $null
try {
  $p = Start-Process $Exe -ArgumentList "`"$Md`"" -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'Notepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  Show-Ghost $main 1100 680

  Cmd $main 67 # IDM_SPLIT_PREVIEW
  $edit = [Q]::VisibleEdit($main)
  $pv = [Z.Kids]::Preview($main)
  Check 'split preview shows both editor and preview' ("$($edit -ne [IntPtr]::Zero) $($pv -ne [IntPtr]::Zero)") 'True True'

  $er = New-Object int[] 4; $pr = New-Object int[] 4
  [Q]::GetWindowRect($edit, $er) | Out-Null
  [Q]::GetWindowRect($pv, $pr) | Out-Null
  Check 'editor is left of preview with center splitter gap' ($er[2] -lt $pr[0]) $true
  Check 'initial heading renders in split preview' ((PreviewText $pv).Contains('Initial Title')) $true

  # Type live Markdown and verify debounced re-render without hiding editor.
  $len = (Text $edit).Length
  [Q]::SendMessageW($edit, 0xB1, [IntPtr]$len, [IntPtr]$len) | Out-Null
  Type-Text $edit "`r`n## Live Heading`r`n"
  Start-Sleep -Milliseconds 450
  Check 'live typing updates preview' ((PreviewText $pv).Contains('Live Heading')) $true
  Check 'editor stays visible during live updates' ([Q]::VisibleEdit($main) -eq $edit) $true

  # Editing commands (F5 time/date) remain active in split mode.
  $beforeLen = (Text $edit).Length
  Cmd $main 27 # IDM_TIME_DATE
  Check 'editing commands work in split mode' ((Text $edit).Length -gt $beforeLen) $true

  # Switch Split -> Full Preview -> Split.
  Cmd $main 54 # IDM_PREVIEW (Full)
  Check 'full preview hides editor' ([Q]::VisibleEdit($main) -eq [IntPtr]::Zero -and [Z.Kids]::Preview($main) -ne [IntPtr]::Zero) $true
  Cmd $main 67 # IDM_SPLIT_PREVIEW
  Check 'switching back to split shows both panes' ([Q]::VisibleEdit($main) -ne [IntPtr]::Zero -and [Z.Kids]::Preview($main) -ne [IntPtr]::Zero) $true

  # Session restore preserves split preview mode + live edits.
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null

  $p = Start-Process $Exe -WindowStyle Hidden -PassThru
  $main = Wait-Top $p.Id 'Notepad' ([NullString]::Value); Start-Sleep -Milliseconds 500
  Show-Ghost $main 1100 680
  $edit2 = [Q]::VisibleEdit($main)
  $pv2 = [Z.Kids]::Preview($main)
  Check 'session restore reopens in split preview' ("$($edit2 -ne [IntPtr]::Zero) $($pv2 -ne [IntPtr]::Zero)") 'True True'
  Check 'restored split preview shows unsaved live heading' ((PreviewText $pv2).Contains('Live Heading')) $true

  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  $p.WaitForExit(5000) | Out-Null
} finally {
  if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  Remove-Item $env:NOTEPAD_SESSION_DIR -Recurse -ErrorAction SilentlyContinue
  Remove-Item $Dir -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
