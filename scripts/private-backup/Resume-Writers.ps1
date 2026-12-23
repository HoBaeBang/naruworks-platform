#requires -Version 5.1
param([Parameter(Mandatory)][int]$Parent)
$ErrorActionPreference='Stop'
$path="$PSScriptRoot\resume.json"
$limit=(Get-Date).AddMinutes(7)
while (Test-Path -LiteralPath $path) {
    if (!(Get-Process -Id $Parent -ErrorAction SilentlyContinue) -or (Get-Date) -gt $limit) { break }
    Start-Sleep -Milliseconds 500
}
if (!(Test-Path -LiteralPath $path)) { exit 0 }
$plan=[IO.File]::ReadAllText($path) | ConvertFrom-Json
if ($plan.project -notmatch '^(naruworks-private|nwtest[a-f0-9]{12})$' -or $plan.ids.Count -ne 2) { exit 1 }
[IO.File]::WriteAllText("$PSScriptRoot\rescued",(Get-Date -Format o))
for ($n=0;$n -lt 90;$n++) {
    foreach ($id in $plan.ids) {
        if ($id -notmatch '^[a-f0-9]{64}$') { exit 1 }
        $labels=docker inspect -f '{{json .Config.Labels}}' $id | ConvertFrom-Json
        if ($labels.'com.docker.compose.project' -ne $plan.project -or $labels.'com.docker.compose.service' -notin 'naru-api','naru-worker') {exit 1}
        if ((docker inspect -f '{{.State.Status}}' $id) -eq 'exited') {docker start $id | Out-Null}
    }
    if ($n -gt 5 -and @($plan.ids | Where-Object {(docker inspect -f '{{.State.Health.Status}}' $_) -eq 'healthy'}).Count -eq 2) { break }
    Start-Sleep -Seconds 2
}
exit 1
