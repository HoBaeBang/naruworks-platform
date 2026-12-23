#requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Init','Backup','PreDeploy','Check','Drill','Daily','Status','Retention')]
    [string]$Action,
    [ValidatePattern('^[a-f0-9]{64}$')][string]$Snapshot
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
$utf = [Text.UTF8Encoding]::new($false)
$phase = 'settings'
$lock = $null
$work = $null
$down = 0
$exit = 1
$report = [ordered]@{ action=$Action; started=(Get-Date -Format o); result='failed' }

function Require($ok, [string]$reason) {
    if (!$ok) { $report.reason=$reason; throw $reason }
}
function Save-Json($path,$value) {
    $tmp = "$path.$([guid]::NewGuid().ToString('N')).tmp"
    [IO.File]::WriteAllText($tmp, ($value | ConvertTo-Json -Depth 12), $utf)
    if ([IO.File]::Exists($path)) { [IO.File]::Replace($tmp,$path,"$tmp.old"); [IO.File]::Delete("$tmp.old") }
    else { [IO.File]::Move($tmp,$path) }
}
function Read-Json($path) { [IO.File]::ReadAllText($path) | ConvertFrom-Json }
function New-Hex {
    $buf = New-Object byte[] 32
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($buf) } finally { $rng.Dispose() }
    [BitConverter]::ToString($buf).Replace('-','').ToLowerInvariant()
}
function Assert-PrivateDir($path) {
    $item = Get-Item -LiteralPath $path
    Require ($item.PSIsContainer -and !($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'directory'
    $rules = (Get-Acl -LiteralPath $path).GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])
    $me = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    Require ($rules.Count -eq 1 -and $rules[0].IdentityReference.Value -eq $me) 'acl'
}
# No subprocess output reaches the scheduler. Dump/tar use binary streams.
function Run-Tool {
    param([string[]]$Argv,[string]$TextIn,[string]$OutputFile,[string]$InputFile,
          [int]$Seconds=90,[switch]$Restic,[string]$At=$PSScriptRoot)
    $si = New-Object Diagnostics.ProcessStartInfo
    $si.FileName = if ($Restic) { $resticExe } else { $dockerExe }
    $si.Arguments = ($Argv | ForEach-Object {
        Require ($_ -notmatch '["\r\n]' -and !($_.EndsWith('\'))) 'argument'
        '"' + $_ + '"'
    }) -join ' '
    $si.UseShellExecute = $false
    $si.CreateNoWindow = $true
    $si.WorkingDirectory = $At
    $si.RedirectStandardInput = $true
    $si.RedirectStandardOutput = $true
    $si.RedirectStandardError = $true
    $si.StandardOutputEncoding = $utf
    if ($Restic) {
        foreach ($k in @($si.EnvironmentVariables.Keys)) {
            if ($k -like 'RESTIC_*') { $si.EnvironmentVariables.Remove($k) }
        }
        $si.EnvironmentVariables['RESTIC_PASSWORD'] = $key
        $si.EnvironmentVariables['RESTIC_REPOSITORY'] = $repo
    }
    $proc = [Diagnostics.Process]::Start($si)
    $outFile = $inFile = $null
    try {
        $errors = $proc.StandardError.ReadToEndAsync()
        if ($OutputFile) {
            $outFile = [IO.File]::Open($OutputFile,'CreateNew','Write','None')
            $read = $proc.StandardOutput.BaseStream.CopyToAsync($outFile)
        } else { $read = $proc.StandardOutput.ReadToEndAsync() }
        $watch = [Diagnostics.Stopwatch]::StartNew()
        if ($InputFile) {
            $inFile = [IO.File]::OpenRead($InputFile)
            $write = $inFile.CopyToAsync($proc.StandardInput.BaseStream)
            Require ($write.Wait($Seconds*1000)) 'write timeout'
        } elseif ($TextIn) {
            $buf = $utf.GetBytes($TextIn)
            $proc.StandardInput.BaseStream.Write($buf,0,$buf.Length)
        }
        $proc.StandardInput.Close()
        Require ($proc.WaitForExit([Math]::Max(1,[int]($Seconds*1000-$watch.ElapsedMilliseconds)))) 'timeout'
        Require ($read.Wait(5000) -and $errors.Wait(5000) -and $proc.ExitCode -eq 0) 'command'
        if (!$OutputFile) { $read.Result.Trim() }
    } finally {
        if (!$proc.HasExited) { $proc.Kill(); $proc.WaitForExit() }
        if ($outFile) { $outFile.Dispose() }
        if ($inFile) { $inFile.Dispose() }
        $proc.Dispose()
    }
}
function Invoke-Engine { Run-Tool -Argv $args }
function Invoke-Restic { Run-Tool -Restic -Seconds 3600 -Argv (@('--no-cache') + $args) }
function Sql($db,$query) {
    Run-Tool -Argv @('exec','-i',$db,'psql','-X','-qAt','-v','ON_ERROR_STOP=1','-U','naru_private','-d','naru_private') -TextIn ("BEGIN READ ONLY; "+$query+"; COMMIT;") -Seconds 15
}
function Inspect-Field($id,$template) { Invoke-Engine inspect -f $template $id }
function Wait-Healthy($id) {
    for ($i=0;$i -lt 40;$i++) {
        if ((Inspect-Field $id '{{.State.Health.Status}}') -eq 'healthy') { return }
        Start-Sleep -Seconds 1
    }
    throw 'unhealthy'
}
function Get-Images {
    $map = [ordered]@{}
    foreach ($svc in $names) {
        $id = Invoke-Engine ps -q --no-trunc --filter "label=com.docker.compose.project=$project" --filter "label=com.docker.compose.service=$svc"
        Require ($id -cmatch '^[0-9a-f]{64}$') 'source'
        $ids[$svc] = $id
        $map[$svc] = Inspect-Field $id '{{.Image}}'
        if ($svc -ne 'app-connector') {
            Require ((Inspect-Field $id '{{.State.Health.Status}}') -eq 'healthy') 'health'
        }
    }
    return $map
}
function Assert-Source {
    foreach ($svc in 'naru-api','naru-worker','postgres') {
        $mount = (Inspect-Field $ids[$svc] '{{json .Mounts}}') | ConvertFrom-Json
        $vol = if ($svc -eq 'postgres') { $pgVolume } else { $storage }
        $target = if ($svc -eq 'postgres') { '/var/lib/postgresql/data' } else { '/data/storage' }
        Require (@($mount).Count -eq 1 -and $mount.Name -eq $vol -and $mount.Destination -eq $target) 'volume'
        if ($svc -ne 'postgres') { Require ((Inspect-Field $ids[$svc] '{{.Config.StopSignal}}') -eq 'SIGINT') 'signal' }
    }
    $configFiles = (Inspect-Field $ids['naru-api'] '{{json .Config.Labels}}' | ConvertFrom-Json).'com.docker.compose.project.config_files'
    Require (($configFiles.Replace('/','\') -split ',') -contains "$release\docker-compose.private.yml") 'revision'
    Require ((Invoke-Engine port $ids.web 8080) -eq "127.0.0.1:$($cfg.Port)") 'binding'
    Require ((Sql $db 'SHOW server_version_num') -match '^16\d{4}$') 'postgres'
    $envLines = [IO.File]::ReadAllLines("$homeDir\.env.private")
    foreach ($name in 'OWNER_EMAIL','ADMIN_EMAILS','PUBLIC_ORIGIN','GOOGLE_CLIENT_ID','GOOGLE_CLIENT_SECRET','CSRF_SECRET') {
        $entry = @($envLines -cmatch "^PRIVATE_$name=.+$")
        Require ($entry.Count -eq 1) 'settings'
        $inside = switch ($name) {
            'OWNER_EMAIL' { 'NARU_PRIVATE_OWNER_EMAIL' }
            'ADMIN_EMAILS' { 'NARU_ADMIN_EMAILS' }
            'CSRF_SECRET' { 'NARU_CSRF_SECRET' }
            'PUBLIC_ORIGIN' { 'NARU_PUBLIC_ORIGIN' }
            default { $name }
        }
        Require ((Invoke-Engine exec $ids['naru-api'] printenv $inside) -ceq $entry[0].Substring($entry[0].IndexOf('=')+1)) 'environment'
    }
    Assert-Owner $ids['naru-api']
}
function Assert-Owner($api) {
    $owner = Invoke-Engine exec $api printenv NARU_PRIVATE_OWNER_EMAIL
    Require ($owner -match '^[a-z0-9.]+@gmail\.com$' -and (Invoke-Engine exec $api printenv NARU_ADMIN_EMAILS) -ceq $owner) 'owner'
}
function Assert-Idle {
    $busy = Sql $db @'
SELECT EXISTS(
 SELECT 1 FROM upload_sessions WHERE status='in_progress'
 UNION ALL SELECT 1 FROM sessions WHERE last_activity_at > now()-interval '10 minutes'
 UNION ALL SELECT 1 FROM background_jobs WHERE locked_at IS NOT NULL AND status NOT IN ('completed','failed')
 UNION ALL SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid() AND state<>'idle'
)
'@
    # The web health probe keeps one pooled upstream connection open.
    $null=Invoke-Engine exec $ids.web wget -q -O /dev/null http://127.0.0.1:8080/readyz
    $tcp = Invoke-Engine exec $ids['naru-api'] cat /proc/net/tcp /proc/net/tcp6
    $connections = @(($tcp -split "\n") -match '^\s*\d+:\s+\w+:1F90\s+\S+\s+01').Count
    $users = (Invoke-Engine ps -q --no-trunc --filter "volume=$storage") -split "\n"
    Require ($users.Count -eq 2 -and $users -contains $ids['naru-api'] -and $users -contains $ids['naru-worker']) 'other writer'
    if ($busy -ne 'f' -or $connections -gt 1) { $report.result='deferred'; throw 'busy' }
}

function Get-Metrics($db) {
    $sql = @'
SELECT json_build_object(
 'server',current_setting('server_version_num'),
 'members',(SELECT count(*) FROM members),
 'docs',(SELECT count(*) FROM docs_documents),
 'drive',(SELECT count(*) FROM drive_items),
 'revisions',(SELECT count(*) FROM file_revisions),
 'attachments',(SELECT count(*) FROM docs_attachments),
 'sessions',(SELECT count(*) FROM sessions),
 'visible',(SELECT visible FROM services WHERE slug='naru-docs' AND kind='native'),
 'schemaOK',(SELECT bool_and(success) FROM _sqlx_migrations),
 'migrations',(SELECT json_agg(json_build_array(version,encode(checksum,'hex'),success) ORDER BY version) FROM _sqlx_migrations),
 'roles',(SELECT json_agg(json_build_array(rolname,rolsuper,rolcreatedb,rolcreaterole,rolcanlogin,rolinherit,rolreplication,rolbypassrls) ORDER BY rolname) FROM pg_roles WHERE rolname NOT LIKE 'pg_%'),
 'acl',(SELECT json_agg(json_build_array(relname,pg_get_userbyid(relowner),relacl) ORDER BY relname) FROM pg_class WHERE relnamespace='public'::regnamespace AND relkind IN ('r','S')),
 'dbowner',(SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname=current_database())
)
'@
    $m = Sql $db $sql | ConvertFrom-Json
    Require ($m.visible -and $m.schemaOK -and $m.roles.Count -eq 1 -and $m.dbowner -eq 'naru_private') 'schema or roles'
    $m
}
function Get-References($db) {
    Sql $db @'
SELECT key,hash FROM (
 SELECT object_key AS key,sha256 AS hash FROM file_revisions
 UNION ALL SELECT object_key,sha256 FROM docs_attachments
 UNION ALL SELECT thumbnail_key,'' FROM drive_files WHERE thumbnail_key IS NOT NULL
 UNION ALL SELECT '.uploads/'||upload_id::text||'/part-'||lpad(part_number::text,5,'0'),sha256
 FROM upload_parts JOIN upload_sessions ON upload_sessions.id=upload_id WHERE status='in_progress'
) r ORDER BY key,hash
'@
}
function Test-Files($inventory,$refs) {
    $files = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
    foreach ($line in ($inventory -split "\n")) {
        if (!$line) { continue }
        Require ($line -cmatch '^([0-9a-f]{64})  \./([a-zA-Z0-9_./-]+)$') 'object format'
        $files.Add($Matches[2],$Matches[1])
    }
    foreach ($ref in ($refs -split "\n")) {
        if (!$ref) {continue}
        $path,$hash = $ref -split '\|',2
        Require ($files.ContainsKey($path) -and (!$hash -or $files[$path] -ceq $hash)) 'missing object'
    }
    $files.Count
}
function Get-Inventory($mount,$image) {
    Run-Tool -Argv @('run','--rm','--network','none','--read-only','--mount',$mount,'--entrypoint','bash',$image,'-euc',
        'set -o pipefail; cd /data/storage; test -z $(find . -type l -print -quit); find . -path ./.tmp -prune -o -type f -print0 | LC_ALL=C sort -z | xargs -r -0 sha256sum')
}
function Test-Web {
    foreach ($item in @(@('/readyz',200),@('/login',200),@('/api/v1/drive/items',401),@('/api/v1/public/reading',401),@('/api/v1/admin/services',401))) {
        $req = [Net.HttpWebRequest]::Create("http://127.0.0.1:$($cfg.Port)$($item[0])")
        $req.Proxy = $null
        $req.AllowAutoRedirect = $false
        $req.Timeout = 5000
        try { $res=$req.GetResponse() } catch [Net.WebException] { $res=$_.Exception.Response }
        Require ($null -ne $res) 'web'
        try { Require ([int]$res.StatusCode -eq $item[1]) 'web status' } finally { $res.Close() }
    }
}
function Copy-Bundle($bundle) {
    $dir = New-Item -ItemType Directory "$bundle\config"
    foreach ($p in '.env.private','owner-edge\Caddyfile','owner-edge\compose.edge.yml','owner-edge\connector.secret') {
        Copy-Item -LiteralPath "$homeDir\$p" -Destination $dir.FullName
    }
    Copy-Item -LiteralPath "$release\docker-compose.private.yml" -Destination $dir.FullName
    Save-Json "$bundle\release.json" ([ordered]@{revision=$cfg.Revision;project=$project;storage=$storage;postgres=$pgVolume;images=$images})
    # Include actual running images, even when tags have since changed.
    $unique = @($images.Values | Sort-Object -Unique)
    Run-Tool -Argv (@('image','save')+$unique) -OutputFile "$bundle\images.tar" -Seconds 900
    Require ((Get-Item "$bundle\images.tar").Length -gt 0) 'images'
}
function Capture-Point($bundle) {
    $script:phase='idle'
    Assert-Idle
    Start-Sleep -Seconds 3
    Assert-Idle
    $script:phase='quiesce'
    $writers = @($ids['naru-api'],$ids['naru-worker'])
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $watchFile = "$PSScriptRoot\resume.json"
    Save-Json $watchFile @{ids=$writers;project=$project}
    $guard = Start-Process -FilePath "$PSHOME\powershell.exe" -WindowStyle Hidden -PassThru -ArgumentList @('-NoProfile','-NonInteractive','-ExecutionPolicy','RemoteSigned','-File',('"' + $PSScriptRoot + '\Resume-Writers.ps1"'),'-Parent',$PID)
    try {
        # Infinite daemon grace: a timeout on the client must never send SIGKILL.
        Require (!$guard.HasExited) 'watchdog start'
        $null=Run-Tool -Argv (@('stop','--timeout','-1')+$writers) -Seconds 40
        foreach ($id in $writers) {
            Require ((Inspect-Field $id '{{.State.Status}}:{{.State.ExitCode}}') -eq 'exited:0') 'unclean'
        }
        Require (!(Invoke-Engine ps -q --filter "volume=$storage")) 'writer'
        Require ((Sql $db "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid() AND backend_type='client backend'") -eq '0') 'database busy'
        $script:phase='dump'
        $metrics=Get-Metrics $db
        $refs=Get-References $db
        $report.point=Get-Date -Format o
        Run-Tool -Argv @('exec',$db,'pg_dump','-U','naru_private','-d','naru_private','-Fc','--lock-wait-timeout=5s') -OutputFile "$bundle\db.dump" -Seconds 90
        $mount="type=volume,src=$storage,dst=/data/storage,readonly,volume-nocopy"
        $img=$images['naru-api']
        $script:phase='archive'
        Run-Tool -Argv @('run','--rm','--network','none','--read-only','--mount',$mount,'--entrypoint','tar',$img,'-C','/data/storage','--exclude=./.tmp','-cf','-','.') -OutputFile "$bundle\storage.tar" -Seconds 120
        $inventory=Get-Inventory $mount $img
        Require ((Sql $db "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid() AND backend_type='client backend'") -eq '0') 'concurrent db'
        Require (!(Test-Path "$PSScriptRoot\rescued")) 'watchdog'
    } finally {
        $original=$script:phase
        $script:phase='resume'
        foreach ($writer in $writers) {
            if ((Inspect-Field $writer '{{.State.Status}}') -eq 'exited') {
                $null=Run-Tool -Argv @('start',$writer) -Seconds 35
            }
        }
        foreach ($id in $writers) {Wait-Healthy $id}
        $report.pauseSeconds=[Math]::Round($timer.Elapsed.TotalSeconds,1)
        Test-Web
        [IO.File]::Delete($watchFile)
        Require ($guard.WaitForExit(10000) -and $guard.ExitCode -eq 0) 'guard'
        $script:phase=$original
    }
    $report.files=Test-Files $inventory $refs
    Save-Json "$bundle\database.json" $metrics
    [IO.File]::WriteAllText("$bundle\files.sha256",[string]$inventory,$utf)
    [IO.File]::WriteAllText("$bundle\refs.txt",[string]$refs,$utf)
    [IO.File]::WriteAllText("$bundle\point.txt",$report.point,$utf)
}

function Invoke-Drill($data) {
    $script:phase='drill'
    $releaseInfo=Read-Json "$data\release.json"
    $dbImage=$releaseInfo.images.postgres
    $apiImage=$releaseInfo.images.'naru-api'
    $manifest=Invoke-Engine run --rm --network none --read-only --mount "type=bind,source=$data\images.tar,target=/archive,readonly" --entrypoint tar $images['naru-api'] -tf /archive
    foreach ($i in $releaseInfo.images.psobject.Properties.Value) {
        Require ($i -cmatch '^sha256:[0-9a-f]{64}$' -and ($manifest -split '\r?\n') -contains $i.Replace('sha256:','blobs/sha256/')) 'image manifest'
    }
    $name='nwdrill'+[guid]::NewGuid().ToString('N')
    $volume=$name+'_storage'
    Require ($name -ne $project -and !(Invoke-Engine ps -aq --filter "name=$name") -and !(Invoke-Engine volume ls -q --filter "name=$name") -and !(Invoke-Engine network ls -q --filter "name=$name")) 'collision'
    $temp="$work\drill"
    $null=New-Item -ItemType Directory $temp
    $owner=@([IO.File]::ReadAllLines("$data\config\.env.private") -cmatch '^PRIVATE_OWNER_EMAIL=')
    Require ($owner.Count -eq 1) 'owner config'
    $addr=$owner[0].Substring('PRIVATE_OWNER_EMAIL='.Length)
    Require ($addr -match '^[a-z0-9.]+@gmail\.com$' -and [IO.File]::ReadAllLines("$data\config\.env.private") -ccontains "PRIVATE_ADMIN_EMAILS=$addr") 'single admin'
    $password=New-Hex
    [IO.File]::WriteAllText("$temp\drill.env","POSTGRES_PASSWORD=$password"+[Environment]::NewLine,$utf)
    $apiSettings=@("DATABASE_URL=postgres://naru_private:$password@postgres:5432/naru_private","NARU_CSRF_SECRET=$(New-Hex)","NARU_PRIVATE_OWNER_EMAIL=$addr","NARU_ADMIN_EMAILS=$addr")
    [IO.File]::WriteAllLines("$temp\api.env",[string[]]$apiSettings,$utf)
    $yaml=@"
services:
  postgres:
    image: $dbImage
    env_file: drill.env
    environment:
      POSTGRES_USER: naru_private
      POSTGRES_DB: naru_private
    volumes: [pgdata:/var/lib/postgresql/data]
    healthcheck:
      test: ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "naru_private"]
      interval: 2s
      timeout: 2s
    logging: {driver: none}
  api:
    image: $apiImage
    env_file: api.env
    environment:
      NARU_BIND_ADDR: 127.0.0.1:18088
      NARU_PUBLIC_ORIGIN: http://127.0.0.1:18088
    volumes: [storage:/data/storage]
    stop_signal: SIGINT
    logging: {driver: none}
networks:
  default:
    internal: true
volumes:
  pgdata:
  storage:
"@
    [IO.File]::WriteAllText("$temp\compose.yml",$yaml,$utf)
    $prefix=@('compose','-p',$name,'--env-file',"$temp\drill.env",'-f',"$temp\compose.yml")
    try {
        $null=Run-Tool -Argv ($prefix+@('up','-d','--pull','never','--no-build','--wait','postgres'))
        $pg=Run-Tool -Argv ($prefix+@('ps','-q','postgres'))
        Require ($pg -match '^[a-f0-9]{64}$' -and $pg -ne $db -and (Invoke-Engine network inspect -f '{{.Internal}}' ($name+'_default')) -eq 'true') 'network'
        Require ((Inspect-Field $pg '{{range .Mounts}}{{.Name}}{{end}}') -eq ($name+'_pgdata') -and !(Invoke-Engine port $pg)) 'pg isolation'
        $null=Run-Tool -Argv @('exec','-i',$pg,'pg_restore','-U','naru_private','-d','naru_private','--single-transaction','--exit-on-error') -InputFile "$data\db.dump" -Seconds 900
        $mount="type=volume,src=$volume,dst=/data/storage"
        $null=Run-Tool -Argv @('run','--rm','-i','--network','none','--mount',$mount,'--entrypoint','tar',$apiImage,'-C','/data/storage','-xf','-') -InputFile "$data\storage.tar" -Seconds 900
        $inventory=Get-Inventory "$mount,readonly,volume-nocopy" $apiImage
        $refs=Get-References $pg
        Require ($inventory -ceq [IO.File]::ReadAllText("$data\files.sha256") -and $refs -ceq [IO.File]::ReadAllText("$data\refs.txt")) 'files'
        $report.files=Test-Files $inventory $refs
        $expected=Read-Json "$data\database.json"
        Require ((Get-Metrics $pg | ConvertTo-Json -Depth 12 -Compress) -ceq ($expected | ConvertTo-Json -Depth 12 -Compress)) 'row counts'
        $null=Run-Tool -Argv ($prefix+@('up','-d','--no-build','--pull','never','--no-deps','api'))
        $api=Run-Tool -Argv ($prefix+@('ps','-q','api'))
        Require ((Inspect-Field $api '{{range .Mounts}}{{.Name}}{{end}}') -eq $volume -and !(Invoke-Engine port $api)) 'api isolation'
        Assert-Owner $api
        $probe=@'
for n in {1..30}; do if (exec 3<>/dev/tcp/127.0.0.1/18088) 2>/dev/null; then break; fi; sleep 1; done
for path in /readyz /api/v1/drive/items /api/v1/admin/services /api/v1/public/reading; do
  exec 3<>/dev/tcp/127.0.0.1/18088
  printf 'GET %s HTTP/1.0\r\nHost: localhost\r\n\r\n' $path >&3
  head -1 <&3 | cut -d' ' -f2
  exec 3>&-
done
'@
        $status=Run-Tool -Argv @('exec','-i',$api,'bash','-es') -TextIn ($probe.Replace([string][char]13,''))
        Require (($status -split '\s+' -join ',') -eq '200,401,401,401') 'api checks'
        Require ((Get-Metrics $pg | ConvertTo-Json -Depth 12 -Compress) -ceq ($expected | ConvertTo-Json -Depth 12 -Compress)) 'startup changes'
        $report.drill=$name
        $report.migrations=$expected.migrations.Count
    } finally {
        # Only this invocation's unique drill resources can be removed.
        Require ($name -match '^nwdrill[a-f0-9]{32}$' -and $volume -ne $storage) 'drill guard'
        $null=Run-Tool -Argv ($prefix+@('down','--volumes','--timeout','30'))
        Require (!(Invoke-Engine volume ls -q --filter "name=$name") -and !(Invoke-Engine network ls -q --filter "name=$name")) 'drill cleanup'
    }
}

function Get-Retention {
    $sets=@(Get-ChildItem -LiteralPath $history -Filter '*.json' | ForEach-Object {Read-Json $_.FullName} | Sort-Object point -Descending)
    $keep=@{}
    $days=@{}; $weeks=@{}; $months=@{}
    foreach ($set in $sets) {
        $dt=[datetime]::Parse($set.point)
        if ($set.action -eq 'PreDeploy') {
            if ($dt -gt (Get-Date).AddDays(-30)) { $keep[$set.snapshot]=$true }
            continue
        }
        $day=$dt.ToString('yyyy-MM-dd')
        $week=$dt.AddDays(-(([int]$dt.DayOfWeek+6)%7)).ToString('yyyy-MM-dd')
        $month=$dt.ToString('yyyy-MM')
        if ($days.Count -lt 14 -and !$days[$day]) { $days[$day]=$true; $keep[$set.snapshot]=$true }
        if ($weeks.Count -lt 8 -and !$weeks[$week]) { $weeks[$week]=$true; $keep[$set.snapshot]=$true }
        if ($months.Count -lt 6 -and !$months[$month]) { $months[$month]=$true; $keep[$set.snapshot]=$true }
    }
    if ($sets.Count) { $keep[$sets[0].snapshot]=$true }
    $verified=@($sets | Where-Object {Test-Path "$history\$($_.snapshot).drilled"})
    if ($verified.Count) { $keep[$verified[0].snapshot]=$true }
    @($sets | Where-Object {!$keep[$_.snapshot]} | ForEach-Object snapshot)
}
function Start-Work {
    if ($Action -eq 'Daily' -and (Test-Path "$root\latest.json")) {
        $last=Read-Json "$root\latest.json"
        if ($last.action -eq 'Daily' -and [datetime]::Parse($last.point) -gt (Get-Date).AddMinutes(-60)) {
            $report.result='duplicate'
            return
        }
    }
    if ($Action -eq 'Init') {
        Require (!(Test-Path $keyPath) -and !(Test-Path $repo)) 'existing repository or key'
        $key=New-Hex
        $enc=[Security.Cryptography.ProtectedData]::Protect($utf.GetBytes($key),$null,'CurrentUser')
        $stream=[IO.File]::Open($keyPath,'CreateNew','Write','None')
        try { $stream.Write($enc,0,$enc.Length) } finally { $stream.Dispose() }
        $null=Invoke-Restic init --repository-version 2
        $null=Invoke-Restic cat config
        return
    }
    $key=$utf.GetString([Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($keyPath),$null,'CurrentUser'))
    if ($Action -eq 'Retention') { $report.candidates=@(Get-Retention); return }
    if ($Action -eq 'Check') { $null=Invoke-Restic check --read-data; $report.fullCheck=$true; return }
    $script:phase='preflight'
    $null=Invoke-Restic cat config
    Require ((Get-TimeZone).Id -eq 'Korea Standard Time') 'timezone'
    Require (!(Get-ChildItem -LiteralPath $root -Directory -Filter 'tmp-*' | Where-Object FullName -ne $work)) 'interrupted cleanup'
    Require ((Invoke-Engine context show) -eq 'desktop-linux' -and (Invoke-Engine info --format '{{.OSType}}') -eq 'linux') 'docker'
    Require (!$env:DOCKER_HOST -and !$env:COMPOSE_FILE -and !$env:COMPOSE_PROJECT_NAME) 'docker overrides'
    Require (!(Test-Path "$PSScriptRoot\resume.json") -and !(Test-Path "$PSScriptRoot\rescued")) 'recovery pending'
    $ids=@{}
    $images=Get-Images
    $db=$ids.postgres
    Assert-Source
    Test-Web
    $dbKiB=[long]((Invoke-Engine exec $db du -sk /var/lib/postgresql/data) -split '\s+')[0]
    $fileKiB=[long]((Invoke-Engine exec $ids['naru-api'] du -sk /data/storage) -split '\s+')[0]
    $report.sourceKiB=$dbKiB+$fileKiB
    $minBytes=10GB+6KB*$report.sourceKiB
    Require ([IO.DriveInfo]::new($root.Substring(0,3)).AvailableFreeSpace -gt $minBytes) 'space'
    $linuxFree=[long](((Invoke-Engine exec $db df -Pk /var/lib/postgresql/data) -split "\n")[-1] -split '\s+')[3]
    Require ($linuxFree*1KB -gt $minBytes) 'engine space'
    $bundle="$work\bundle"
    $latest="$root\latest.json"
    $now=Get-Date
    $monthly="$root\last-drill.json"
    $weekly="$root\last-check.json"
    $doDrill=$Action -eq 'Drill' -or ($Action -eq 'Daily' -and (!(Test-Path $monthly) -or (Read-Json $monthly).month -ne $now.ToString('yyyy-MM')))
    $full=$doDrill -or ($Action -eq 'Daily' -and (!(Test-Path $weekly) -or [datetime]::Parse((Read-Json $weekly).at) -lt $now.AddDays(-7)))
    if ($Action -eq 'Drill') {
        if (!$Snapshot) { $Snapshot=(Read-Json $latest).snapshot }
        Require ($Snapshot -cmatch '^[a-f0-9]{64}$' -and (Test-Path "$history\$Snapshot.json")) 'snapshot'
    } else {
        Assert-Idle
        $script:phase='images'
        $null=New-Item -ItemType Directory $bundle
        Copy-Bundle $bundle
        Capture-Point $bundle
        $script:phase='seal'
        $files=@(Get-ChildItem -LiteralPath $bundle -File -Recurse -Force | ForEach-Object {
            @{file=$_.FullName.Substring($bundle.Length+1);hash=(Get-FileHash -LiteralPath $_.FullName).Hash}
        })
        Save-Json "$bundle\manifest.json" $files
        $json=Run-Tool -Restic -At $bundle -Seconds 3600 -Argv @('--no-cache','backup','--json','--host','naru-private','--tag',$Action,'.')
        $summary=($json -split "\n")[-1] | ConvertFrom-Json
        Require ($summary.message_type -eq 'summary' -and $summary.snapshot_id -cmatch '^[0-9a-f]{64}$') 'snapshot'
        $Snapshot=$summary.snapshot_id
        $report.bytes=$summary.total_bytes_processed
        $report.added=$summary.data_added_packed
    }
    $report.snapshot=$Snapshot
    $script:phase='check'
    if ($full) { $null=Invoke-Restic check --read-data; $report.fullCheck=$true }
    else { $null=Invoke-Restic check }
    $target="$work\verify"
    $null=Invoke-Restic restore $Snapshot --target $target --verify
    $list=@(Get-ChildItem -LiteralPath $target -Filter manifest.json -File -Recurse)
    Require ($list.Count -eq 1) 'manifest'
    $data=$list[0].DirectoryName
    foreach ($f in (Read-Json $list[0].FullName)) {
        Require ($f.file -match '^(config\\)?[.a-zA-Z0-9_-]+$' -and (Get-FileHash -LiteralPath "$data\$($f.file)").Hash -eq $f.hash) 'checksum'
    }
    if ($doDrill) { Invoke-Drill $data }
    $script:phase='final health'
    Test-Web
    $null=Get-Images
    if ($full) { Save-Json $weekly @{at=Get-Date -Format o} }
    if ($doDrill) {
        Save-Json $monthly @{month=$now.ToString('yyyy-MM');snapshot=$Snapshot}
        [IO.File]::WriteAllText("$history\$Snapshot.drilled",(Get-Date -Format o))
    }
    if ($Action -ne 'Drill') {
        $report.candidates=@(Get-Retention)
    }
}
try {
    $cfg=Read-Json "$PSScriptRoot\settings.json"
    $root=$cfg.RepositoryRoot
    $project=$cfg.Project
    $homeDir=$cfg.Deployment
    $release="$homeDir\$($cfg.Revision)"
    $repo="$root\restic"
    $history="$root\history"
    $keyPath="$PSScriptRoot\keys\repository.dpapi"
    $names=@('postgres','naru-api','naru-worker','web','private-entry','app-connector')
    $storage=$project+'_storage'
    $pgVolume=$project+'_pgdata'
    Require ($project -match '^(naruworks-private|nwtest[a-f0-9]{12})$' -and $cfg.Revision -match '^[a-f0-9]{40}$') 'project'
    Require ($root -match '^[A-Za-z]:\\' -and $root -ne $PSScriptRoot -and $root -ne $homeDir) 'root'
    Assert-PrivateDir $root
    Assert-PrivateDir $PSScriptRoot
    Assert-PrivateDir "$PSScriptRoot\keys"
    if ($Action -eq 'Status') {
        foreach ($file in 'latest','last-run','last-drill','last-check','alert') {
            if (Test-Path "$root\$file.json") { [IO.File]::ReadAllText("$root\$file.json") }
        }
        exit 0
    }
    $phase='lock'
    $lock=[IO.File]::Open("$root\run.lock",'OpenOrCreate','ReadWrite','None')
    if (!(Test-Path $history)) { $null=New-Item -ItemType Directory $history }
    $phase='tools'
    $dockerExe=(Get-Command docker.exe -CommandType Application).Source
    $resticExe="$PSScriptRoot\restic_0.18.1_windows_amd64.exe"
    Require ((Get-FileHash $resticExe).Hash -eq '034B7BF67A23049D30D58DDF4FB318239726CC74728B80BFF876DE824F2FC786') 'restic'
    $work=Join-Path $root ('tmp-'+[guid]::NewGuid().ToString('N'))
    $null=New-Item -ItemType Directory $work
    Start-Work
    if ($report.result -ne 'duplicate') { $report.result='ok' }
    $exit=0
} catch {
    $report.phase=$phase
    $report.line=$_.InvocationInfo.ScriptLineNumber
    $report.errorType=$_.Exception.GetType().Name
    if ($report.result -eq 'deferred') { $exit=2 }
} finally {
    if ($lock) {
        try {
            if ($work -and (Test-Path -LiteralPath $work)) {
                $real=(Resolve-Path -LiteralPath $work).Path
                Require ((Split-Path $real -Parent) -eq $root -and (Split-Path $real -Leaf) -match '^tmp-[0-9a-f]{32}$' -and $real -eq $work) 'temporary path'
                Remove-Item -LiteralPath $real -Recurse -Force -ErrorAction Stop
            }
        } catch { $exit=1; $report.result='failed'; $report.phase='cleanup' }
        try {
            $report.finished=Get-Date -Format o
            if ($report.result -eq 'ok' -and $exit -eq 0 -and $Action -in 'Backup','Daily','PreDeploy') {
                Save-Json "$history\$($report.snapshot).json" $report
                Save-Json "$root\latest.json" $report
            }
            if ($exit -ne 0) { Save-Json "$root\alert.json" $report }
            Save-Json "$root\last-run.json" $report
        } catch { $exit=1; $report.result='failed'; $report.phase='record' }
        $lock.Dispose()
    }
}
$report | ConvertTo-Json -Depth 5 -Compress
exit $exit
