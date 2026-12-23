#requires -Version 5.1
# Orca scheduled precheck. Always pass control to the reporting step.
$ErrorActionPreference='Stop'
$code=1
$result='failed'
$phase='launcher'
$start=Get-Date -Format o
try {
    $output=& "$PSHOME\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy RemoteSigned -File "$PSScriptRoot\Invoke-NaruBackup.ps1" -Action Daily 2>$null
    $code=$LASTEXITCODE
    $record=($output | Select-Object -Last 1) | ConvertFrom-Json
    if ($record.result -in 'ok','deferred','failed','duplicate') {
        $result=$record.result
        $phase=$record.phase
    }
} catch { $result='failed'; $code=1 }
$summary=[ordered]@{started=$start;finished=Get-Date -Format o;result=$result;phase=$phase;backupExit=$code}
[IO.File]::WriteAllText("$PSScriptRoot\scheduled.json",($summary | ConvertTo-Json))
if ($code -ne 0) {
    try {
        Add-Type -AssemblyName System.Windows.Forms
        Add-Type -AssemblyName System.Drawing
        $notice=New-Object Windows.Forms.NotifyIcon
        $notice.Icon=[Drawing.SystemIcons]::Warning
        $notice.Visible=$true
        $notice.ShowBalloonTip(10000,'NaruWorks',"Backup: $result. Check Orca and scheduled.json.",[Windows.Forms.ToolTipIcon]::Warning)
        Start-Sleep -Seconds 10
        $notice.Dispose()
    } catch { }
}
# A non-zero precheck would skip the agent that reports failures.
exit 0
