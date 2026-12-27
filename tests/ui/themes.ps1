# Themes and settings.toml in the real app: first-start import from the registry,
# a theme file that recolors the open window when it is saved, a bad file, two
# windows that follow each other, and edits to the file that a save must keep.
# Usage: pwsh tests/ui/themes.ps1 [-Exe path\to\Notepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\Notepad.exe'))
. "$PSScriptRoot\lib.ps1"

$script:failed = $false
$Conf = $env:NOTEPAD_CONFIG_DIR
$File = "$Conf\settings.toml"
$Shot = Join-Path $env:TEMP "notepad-themes$TestId.png"
$ps = @()
function Launch {
  $q = Start-Process $Exe -WindowStyle Hidden -PassThru
  $script:ps += $q
  $m = Wait-Top $q.Id 'Notepad' ([NullString]::Value); Start-Sleep -Milliseconds 400
  Show-Ghost $m 800 500
  $q; $m
}
# The color in the middle of the editor, as RRGGBB.
function Middle($m) {
  Snap $m $Shot
  $b = [Drawing.Bitmap]::FromFile($Shot)
  try { '{0:X6}' -f ($b.GetPixel([int]($b.Width / 2), [int]($b.Height / 2)).ToArgb() -band 0xFFFFFF) } finally { $b.Dispose() }
}
# The same, once it is $want or 3 seconds have passed.
function Middle-Is($m, $want) {
  for ($i = 0; $i -lt 15; $i++) { $c = Middle $m; if ($c -eq $want) { break }; Start-Sleep -Milliseconds 200 }
  $c
}
function Close-App($q, $m) { [Q]::PostMessageW($m, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; $q.WaitForExit(5000) | Out-Null }
function Theme($id, $text) { New-Item -ItemType Directory -Force "$Conf\themes" | Out-Null; [IO.File]::WriteAllText("$Conf\themes\$id.toml", $text) }

try {
  # An update from a version that kept everything in the registry.
  Remove-Item $File
  New-Item $TestKey -Force | Out-Null
  Set-ItemProperty $TestKey fDarkMode 0 -Type DWord
  Set-ItemProperty $TestKey lfFaceName 'Consolas'
  Set-ItemProperty $TestKey iPointSize 135 -Type DWord
  $q, $m = Launch
  Check 'an update keeps light mode' (Middle-Is $m 'FFFFFF') 'FFFFFF'
  Close-App $q $m
  $t = Get-Content $File
  Check 'and moves the choices to settings.toml' "$($t -contains 'mode = "light"') $($t -contains 'face = "Consolas"') $($t -contains 'size = 13.5')" 'True True True'
  Check 'the registry keeps its old values' (Get-ItemProperty $TestKey).iPointSize 135

  # A new user.
  Remove-Item $File; Remove-Item $TestKey -Recurse
  $q, $m = Launch; Close-App $q $m
  $t = Get-Content $File
  Check 'a new user gets Geist Mono and follows Windows' "$($t -contains 'face = "Geist Mono"') $($t -contains 'mode = "system"')" 'True True'

  # Live theme files.
  Set-Settings
  Theme 'mine' "base = `"suite-dark`"`n[colors]`nbg = `"#102030`"`n"
  $q, $m = Launch
  $q2, $m2 = Launch
  $built = Middle $m
  [IO.File]::WriteAllText($File, "# my note`nfuture_setting = 7`n[appearance]`nmode = `"dark`"`ndark_theme = `"mine`"`n")
  Check 'choosing a theme in settings.toml recolors the window' (Middle-Is $m '102030') '102030'
  Check 'and the other window' (Middle-Is $m2 '102030') '102030'
  Theme 'mine' "base = `"suite-dark`"`n[colors]`nbg = `"#301020`"`n"
  Check 'saving the theme file recolors the open window' (Middle-Is $m '301020') '301020'
  Theme 'mine' "base = `"suite-dark`"`n[colors]`nbg = `"oops`"`n"
  Check 'a bad color falls back to the base theme' (Middle-Is $m $built) $built
  Check 'and the window lives' $q.HasExited $false

  # Choosing in one window: the other follows, and the user's own lines stay.
  Cmd $m 69
  Check 'light in one window' ((Middle-Is $m 'FFFFFF')) 'FFFFFF'
  Check 'is light in the other' ((Middle-Is $m2 'FFFFFF')) 'FFFFFF'
  Cmd $m2 62 # line numbers off, in the second window only
  Close-App $q2 $m2; Close-App $q $m
  $t = Get-Content $File
  Check 'saving keeps comments and unknown settings' "$($t -contains '# my note') $($t -contains 'future_setting = 7')" 'True True'
  Check 'both windows keep their change' "$($t -contains 'mode = "light"') $(@($t -match '^line_numbers').Count)" 'True 1'

  # Settings > Theme lists the user's themes, and one can be picked there.
  Theme 'mine' "name = `"Harbour`"`nbase = `"suite-dark`"`n[colors]`nbg = `"#102030`"`n"
  Set-Settings
  $q, $m = Launch
  Add-Type -Name Tm -Namespace Z -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr h, int i); [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr h);'
  [Q]::PostMessageW($m, 0x112, [IntPtr]0xF100, [IntPtr][int][char]'f') | Out-Null; Start-Sleep -Milliseconds 400 # Alt+F
  [Q]::PostMessageW($m, 0x100, [IntPtr]0x25, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 400 # Left: the gear
  $gear = [Q]::SendMessageW([Q]::Top($q.Id, '#32768', [NullString]::Value), 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero) # MN_GETHMENU
  $themes = [IntPtr]::Zero
  for ($i = 0; $i -lt 12 -and $themes -eq [IntPtr]::Zero; $i++) { $themes = [Z.Tm]::GetSubMenu($gear, $i) }
  [Q]::PostMessageW($m, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 300 # WM_CANCELMODE
  [Q]::SendMessageW($m, 0x117, $themes, [IntPtr]::Zero) | Out-Null # WM_INITMENUPOPUP fills it
  Check 'the Theme menu has 3 modes, 3 themes, 3 commands' ([Z.Tm]::GetMenuItemCount($themes)) 11
  Cmd $m 302 # the first after the two built-in ones
  Check 'picking a theme in the menu recolors the window' (Middle-Is $m '102030') '102030'
  Close-App $q $m

  # New theme from the one that shows.
  Set-Settings
  $q, $m = Launch
  Cmd $m 71; Start-Sleep -Milliseconds 500
  Check 'New theme writes a file' (Test-Path "$Conf\themes\my-theme.toml") $true
  Check 'and opens it' (Title $m) 'my-theme.toml - Notepad'
  Check 'and chooses it' ((Get-Content $File) -contains 'dark_theme = "my-theme"') $true
} finally {
  $ps | Where-Object { -not $_.HasExited } | ForEach-Object { Stop-Process -Id $_.Id -Force }
  Start-Sleep -Milliseconds 200
  Remove-Item $Conf, $TestKey, $Shot -Recurse -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
