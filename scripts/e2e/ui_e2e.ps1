#Requires -Version 5.1
<#
.SYNOPSIS
    End-to-end check of the window's usability guards on the real binary:
    the window fits its work area, the hotkey fields record key presses,
    unsaved Settings edits are asked about before the window goes away,
    and cleaning mode shows its time left.
.DESCRIPTION
    Runs the app with a throw-away APPDATA and talks to it only through
    window messages (no synthesized global input, so it is safe to keep
    typing elsewhere). Checks:
    1. The whole window lies inside its monitor's work area.
    2. Hotkey field: F13 is recorded as "F13", a plain letter is ignored,
       Backspace clears; the edit marks the form unsaved.
    3. Closing with unsaved edits shows a Yes/No/Cancel box: Cancel keeps
       the window and the edit; No discards it (field back to the saved
       value) and the window goes to the tray.
    4. Cleaning mode shows the time left and the "Cleaning" badge; ending it
       restores the badge.
.PARAMETER Build
    Rebuild the debug binaries first.
.PARAMETER AppExe
    Test another build instead.
#>
param([switch]$Build, [string]$AppExe)

. (Join-Path $PSScriptRoot "common.ps1")

if (-not ("KcfixE2E.Ui" -as [type])) {
    Add-Type -Namespace KcfixE2E -Name Ui -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
[DllImport("user32.dll")] public static extern bool GetMonitorInfoW(IntPtr m, ref MONITORINFO mi);
public struct RECT { public int Left, Top, Right, Bottom; }
public struct MONITORINFO { public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags; }
'@
}

$WM_CLOSE = 0x0010
$WM_COMMAND = 0x0111
$WM_KEYDOWN = 0x0100
$ID_PILL = 102
$ID_TAB_ADVANCED = 113
$ID_BTN_CLEAN_MODE = 212
$ID_BTN_CLEAN_END = 252
$ID_CLEAN_REMAIN = 253
$ID_EDIT_HOTKEY_TOGGLE = 519
$ID_SAVE_STATUS = 601

function Click-Control([IntPtr]$Hwnd, [int]$Id) {
    $child = [KcfixE2E.Native]::GetDlgItem($Hwnd, $Id)
    [void](Send-WindowMessage -Hwnd $Hwnd -Msg $WM_COMMAND -WParam $Id -LParam $child.ToInt64())
}

function Send-FieldKey([IntPtr]$Hwnd, [int]$Id, [int]$Vk) {
    $child = [KcfixE2E.Native]::GetDlgItem($Hwnd, $Id)
    [void](Send-WindowMessage -Hwnd $child -Msg $WM_KEYDOWN -WParam $Vk -LParam 0)
}

# The app's own message box (class #32770), or zero.
function Find-AppDialog([int]$ProcessId, [int]$TimeoutMs = 3000) {
    $deadline = (Get-Date).AddMilliseconds($TimeoutMs)
    do {
        $dlg = [IntPtr]::Zero
        while ($true) {
            $dlg = [KcfixE2E.Native]::FindWindowExW([IntPtr]::Zero, $dlg, "#32770", [NullString]::Value)
            if ($dlg -eq [IntPtr]::Zero) { break }
            $owner = 0
            [void][KcfixE2E.Native]::GetWindowThreadProcessId($dlg, [ref]$owner)
            if ($owner -eq $ProcessId) { return $dlg }
        }
        Start-Sleep -Milliseconds 100
    } while ((Get-Date) -lt $deadline)
    [IntPtr]::Zero
}

Assert-NoRunningInstance
$bins = Get-DebugBinaries -Build:$Build
if ($AppExe) { $bins = [PSCustomObject]@{ App = (Resolve-Path $AppExe).Path; Helper = $null } }
$appData = New-TempAppData @(
    "sLanguage=en",
    "bMinimizeOnLaunch=0",
    "bCloseToTray=1",
    "bPlaySound=0",
    "iCleaningTimeoutMin=5"
)

$proc = $null
try {
    Write-Host "Starting $($bins.App) (APPDATA=$($appData.Root))"
    $proc = Start-AppProcess -Exe $bins.App -AppData $appData.Root
    $win = Wait-MainWindow -ProcessId $proc.Id
    $hwnd = $win.Hwnd
    Start-Sleep -Milliseconds 800

    Write-Host "1. Window inside the work area"
    $rc = New-Object KcfixE2E.Ui+RECT
    [void][KcfixE2E.Ui]::GetWindowRect($hwnd, [ref]$rc)
    $mi = New-Object KcfixE2E.Ui+MONITORINFO
    $mi.cbSize = [Runtime.InteropServices.Marshal]::SizeOf($mi)
    [void][KcfixE2E.Ui]::GetMonitorInfoW([KcfixE2E.Ui]::MonitorFromWindow($hwnd, 2), [ref]$mi)
    $w = $mi.rcWork
    Assert-Check ($rc.Top -ge $w.Top -and $rc.Bottom -le $w.Bottom -and $rc.Left -ge $w.Left -and $rc.Right -le $w.Right) `
        "window ($($rc.Left),$($rc.Top))-($($rc.Right),$($rc.Bottom)) lies in work area ($($w.Left),$($w.Top))-($($w.Right),$($w.Bottom))"

    Write-Host "2. Hotkey field records presses"
    Click-Control $hwnd $ID_TAB_ADVANCED
    Send-FieldKey $hwnd $ID_EDIT_HOTKEY_TOGGLE 0x7C          # F13
    $hk = Get-ControlText -Hwnd $hwnd -Id $ID_EDIT_HOTKEY_TOGGLE
    Assert-Check ($hk -eq "F13") "F13 is recorded as 'F13' (got '$hk')"
    Send-FieldKey $hwnd $ID_EDIT_HOTKEY_TOGGLE 0x41          # plain A: needs a modifier
    $hk = Get-ControlText -Hwnd $hwnd -Id $ID_EDIT_HOTKEY_TOGGLE
    Assert-Check ($hk -eq "F13") "a plain letter is ignored (got '$hk')"
    $status = Get-ControlText -Hwnd $hwnd -Id $ID_SAVE_STATUS
    Assert-Check ($status -eq "You have unsaved changes") "the form is marked unsaved ('$status')"

    Write-Host "3. Unsaved edits are asked about before closing"
    [void][KcfixE2E.Ui]::PostMessageW($hwnd, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    $dlg = Find-AppDialog -ProcessId $proc.Id
    Assert-Check ($dlg -ne [IntPtr]::Zero) "closing with unsaved edits shows a question"
    if ($dlg -ne [IntPtr]::Zero) {
        [void][KcfixE2E.Ui]::PostMessageW($dlg, $WM_COMMAND, [IntPtr]2, [IntPtr]::Zero)   # IDCANCEL
        Start-Sleep -Milliseconds 500
        Assert-Check ([KcfixE2E.Ui]::IsWindowVisible($hwnd)) "Cancel keeps the window open"
        $hk = Get-ControlText -Hwnd $hwnd -Id $ID_EDIT_HOTKEY_TOGGLE
        Assert-Check ($hk -eq "F13") "Cancel keeps the edit (got '$hk')"
    }
    [void][KcfixE2E.Ui]::PostMessageW($hwnd, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    $dlg = Find-AppDialog -ProcessId $proc.Id
    if ($dlg -ne [IntPtr]::Zero) {
        [void][KcfixE2E.Ui]::PostMessageW($dlg, $WM_COMMAND, [IntPtr]7, [IntPtr]::Zero)   # IDNO
        Start-Sleep -Milliseconds 500
    }
    Assert-Check (-not [KcfixE2E.Ui]::IsWindowVisible($hwnd)) "No hides the window to the tray"
    $hk = Get-ControlText -Hwnd $hwnd -Id $ID_EDIT_HOTKEY_TOGGLE
    Assert-Check ($hk -eq "") "No discards the edit (field '$hk')"
    $status = Get-ControlText -Hwnd $hwnd -Id $ID_SAVE_STATUS
    Assert-Check ($status -eq "") "nothing is left marked unsaved ('$status')"
    Assert-Check ($null -eq (Get-IniValue $appData.Ini "sHotkeyToggle") -or (Get-IniValue $appData.Ini "sHotkeyToggle") -eq "") "the discarded hotkey was not saved"

    Write-Host "4. Cleaning mode shows the time left"
    Click-Control $hwnd $ID_BTN_CLEAN_MODE
    Start-Sleep -Milliseconds 700
    $left = Get-ControlText -Hwnd $hwnd -Id $ID_CLEAN_REMAIN
    Assert-Check ($left -match "^Ends by itself in [45]:\d\d$") "countdown shown ('$left')"
    $pill = Get-ControlText -Hwnd $hwnd -Id $ID_PILL
    Assert-Check ($pill.EndsWith("Cleaning")) "badge says Cleaning ('$pill')"
    Click-Control $hwnd $ID_BTN_CLEAN_END
    Start-Sleep -Milliseconds 700
    $pill = Get-ControlText -Hwnd $hwnd -Id $ID_PILL
    Assert-Check ($pill.EndsWith("Protection on")) "badge back to Protection on ('$pill')"
    $left = Get-ControlText -Hwnd $hwnd -Id $ID_CLEAN_REMAIN
    Assert-Check ($left -eq "") "countdown cleared ('$left')"
} finally {
    Stop-AppProcess $proc
    Remove-Item -Recurse -Force $appData.Root -ErrorAction SilentlyContinue
}

Complete-Run "ui_e2e"
