<#
.SYNOPSIS
  Installs work without Docker on Windows Server 2019+ (and Windows 10/11).

.DESCRIPTION
  Run in an elevated PowerShell:

    .\install.ps1 -Url https://work.example.com [-Domain work.example.com] [-Version 0.4.1]
    .\install.ps1 -Url ... -Bundle .\work-0.4.1-windows-x64.tar.gz     # from a file, no download
    .\install.ps1 -Uninstall [-Purge]

  Installs PostgreSQL (through winget or Chocolaterey, unless you pass -DatabaseUrl for an existing server),
  a private Node.js, the backend and the frontend. Both run as scheduled tasks at start-up under their own
  low-privilege account, and restart themselves when they stop. With -Domain, Caddy provides https.
  Running it again upgrades: configuration, database and uploads stay as they are.
#>
[CmdletBinding()]
param(
  [string]$Url,
  [string]$Domain,
  [string]$Version,
  [string]$Bundle,
  [string]$DatabaseUrl,
  [switch]$Uninstall,
  [switch]$Purge
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 -bor [Net.SecurityProtocolType]::Tls13

$Repo = if ($env:WORK_REPO) { $env:WORK_REPO } else { 'EversIT/work' }
$NodeMajor = 24
$Prefix = Join-Path $env:ProgramFiles 'work'
$Conf = Join-Path $env:ProgramData 'work'
$Data = Join-Path $Conf 'data'
$EnvFile = Join-Path $Conf 'work.env'
$SvcUser = 'work-svc'
$Tasks = 'work-backend', 'work-frontend', 'work-caddy'

function Say($m) { Write-Host "==> $m" -ForegroundColor Cyan }
function Die($m) { throw $m }

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrator')) {
  Die 'Run this in an elevated PowerShell (Run as administrator).'
}

function Remove-Tasks {
  foreach ($t in $Tasks) {
    if (Get-ScheduledTask -TaskName $t -ErrorAction SilentlyContinue) {
      Stop-ScheduledTask -TaskName $t -ErrorAction SilentlyContinue
      Unregister-ScheduledTask -TaskName $t -Confirm:$false
    }
  }
  # Scheduled tasks stop their wrapper but not always the child process.
  Get-Process work-backend, caddy -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Prefix*" -or $_.Path -like "$Conf*" } | Stop-Process -Force
  Get-CimInstance Win32_Process -Filter "Name='node.exe'" | Where-Object { $_.ExecutablePath -like "$Prefix*" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
}

# ---------------------------------------------------------------- uninstall
if ($Uninstall) {
  Say 'Removing the scheduled tasks'
  Remove-Tasks
  Remove-NetFirewallRule -DisplayName 'work https' -ErrorAction SilentlyContinue
  if (Test-Path $Prefix) { Remove-Item $Prefix -Recurse -Force }
  if ($Purge) {
    Say 'Deleting configuration and uploads (-Purge). The database stays: drop it in PostgreSQL if you want it gone.'
    if (Test-Path $Conf) { Remove-Item $Conf -Recurse -Force }
    if (Get-LocalUser -Name $SvcUser -ErrorAction SilentlyContinue) { Remove-LocalUser -Name $SvcUser }
  } else {
    Write-Host "Kept $Conf and the database. -Purge deletes the folder too."
  }
  return
}

if (-not $Url) { Die '-Url is required: the address people type in the browser, e.g. https://work.example.com' }
if ($Url -notmatch '^https?://') { Die '-Url must start with http:// or https://' }
$Url = $Url.TrimEnd('/')

$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } elseif ([Environment]::Is64BitOperatingSystem) { 'x64' } else { Die 'A 64-bit Windows is required.' }

function Get-Sha256($p) { (Get-FileHash -Algorithm SHA256 -LiteralPath $p).Hash.ToLower() }
function New-Secret([int]$bytes, [switch]$Hex) {
  $b = New-Object byte[] $bytes
  [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b)
  if ($Hex) { -join ($b | ForEach-Object { $_.ToString('x2') }) } else { [Convert]::ToBase64String($b) }
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("work-install-" + [guid]::NewGuid())
New-Item -ItemType Directory $tmp | Out-Null
try {
  # ------------------------------------------------------------- PostgreSQL
  $dbPass = $null
  if (-not (Test-Path $EnvFile)) {
    if ($DatabaseUrl) {
      Say 'Using the PostgreSQL server you passed with -DatabaseUrl'
    } else {
      Say 'Installing PostgreSQL 17'
      $pgRoot = Join-Path $env:ProgramFiles 'PostgreSQL\17'
      $superPass = New-Secret 24 -Hex
      if (-not (Test-Path "$pgRoot\bin\psql.exe")) {
        if (Get-Command winget -ErrorAction SilentlyContinue) {
          winget install --id PostgreSQL.PostgreSQL.17 --silent --accept-package-agreements --accept-source-agreements --override "--mode unattended --superpassword $superPass --serverport 5432"
        } elseif (Get-Command choco -ErrorAction SilentlyContinue) {
          choco install postgresql17 -y --params "/Password:$superPass"
        } else {
          Die 'Neither winget nor Chocolatey found. Install PostgreSQL 15+ yourself, create a database and a user, and run this again with -DatabaseUrl postgres://user:password@host:5432/db'
        }
        if (-not (Test-Path "$pgRoot\bin\psql.exe")) { Die "PostgreSQL did not install to $pgRoot; install it yourself and use -DatabaseUrl." }
      } else {
        Die "PostgreSQL is already installed at $pgRoot but its administrator password is unknown to this script. Create a database and user for work yourself and run again with -DatabaseUrl."
      }
      $dbPass = New-Secret 24 -Hex
      $env:PGPASSWORD = $superPass
      & "$pgRoot\bin\psql.exe" -h 127.0.0.1 -U postgres -v ON_ERROR_STOP=1 -q -c "CREATE ROLE work LOGIN PASSWORD '$dbPass'" -c 'CREATE DATABASE work OWNER work'
      if ($LASTEXITCODE) { Die 'Could not create the work database.' }
      Remove-Item Env:PGPASSWORD
      $DatabaseUrl = "postgres://work:$dbPass@127.0.0.1:5432/work"
    }
  }

  # ------------------------------------------------------------- Node.js (private copy)
  $nodeExe = Join-Path $Prefix 'node\node.exe'
  $nodeOk = (Test-Path $nodeExe) -and ([int](& $nodeExe -p 'process.versions.node.split(".")[0]') -ge $NodeMajor)
  if (-not $nodeOk) {
    Say "Installing Node.js $NodeMajor"
    $base = "https://nodejs.org/dist/latest-v$NodeMajor.x"
    $sums = (Invoke-WebRequest "$base/SHASUMS256.txt" -UseBasicParsing).Content
    $m = [regex]::Match($sums, "([0-9a-f]{64})\s+(node-v[0-9.]+-win-$arch\.zip)")
    if (-not $m.Success) { Die "No Node.js $NodeMajor build for win-$arch." }
    $zip = Join-Path $tmp $m.Groups[2].Value
    Invoke-WebRequest "$base/$($m.Groups[2].Value)" -OutFile $zip -UseBasicParsing
    if ((Get-Sha256 $zip) -ne $m.Groups[1].Value) { Die 'Node.js download does not match its checksum.' }
    Expand-Archive $zip -DestinationPath (Join-Path $tmp 'node')
    if (Test-Path (Join-Path $Prefix 'node')) { Remove-Item (Join-Path $Prefix 'node') -Recurse -Force }
    New-Item -ItemType Directory $Prefix -Force | Out-Null
    Move-Item (Get-ChildItem (Join-Path $tmp 'node') | Select-Object -First 1).FullName (Join-Path $Prefix 'node')
  }

  # ------------------------------------------------------------- the bundle
  if (-not $Bundle) {
    if (-not $Version) {
      Say 'Looking up the newest release'
      $Version = (Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest").tag_name -replace '^v', ''
    }
    $name = "work-$Version-windows-$arch.tar.gz"
    Say "Downloading work $Version (windows/$arch)"
    $Bundle = Join-Path $tmp $name
    Invoke-WebRequest "https://github.com/$Repo/releases/download/v$Version/$name" -OutFile $Bundle -UseBasicParsing
    $want = ((Invoke-WebRequest "https://github.com/$Repo/releases/download/v$Version/$name.sha256" -UseBasicParsing).Content.Trim() -split '\s+')[0]
    if ((Get-Sha256 $Bundle) -ne $want.ToLower()) { Die 'Bundle does not match its checksum.' }
  }
  if (-not (Test-Path $Bundle)) { Die "Bundle not found: $Bundle" }
  $unpack = Join-Path $tmp 'unpack'
  New-Item -ItemType Directory $unpack | Out-Null
  & (Join-Path $env:SystemRoot 'System32\tar.exe') -xzf $Bundle -C $unpack --strip-components=1
  if ($LASTEXITCODE) { Die 'Could not unpack the bundle.' }
  $Version = (Get-Content (Join-Path $unpack 'VERSION') -Raw).Trim()

  # ------------------------------------------------------------- account and folders
  if (-not (Get-LocalUser -Name $SvcUser -ErrorAction SilentlyContinue)) {
    $svcPass = New-Secret 24 -Hex
    New-LocalUser -Name $SvcUser -Password (ConvertTo-SecureString $svcPass -AsPlainText -Force) -PasswordNeverExpires -UserMayNotChangePassword -Description 'Runs work (backend and frontend)' | Out-Null
    $script:svcPassNew = $svcPass
  }
  foreach ($d in $Conf, $Data, (Join-Path $Data 'uploads'), (Join-Path $Data 'backups'), (Join-Path $Data 'logs')) { New-Item -ItemType Directory $d -Force | Out-Null }

  Say 'Stopping the services for the update'
  Remove-Tasks

  Say "Installing work $Version into $Prefix"
  foreach ($d in 'bin', 'frontend') { if (Test-Path (Join-Path $Prefix $d)) { Remove-Item (Join-Path $Prefix $d) -Recurse -Force } }
  New-Item -ItemType Directory (Join-Path $Prefix 'bin') -Force | Out-Null
  Copy-Item (Join-Path $unpack 'bin\work-backend.exe') (Join-Path $Prefix 'bin\work-backend.exe')
  Copy-Item (Join-Path $unpack 'frontend') (Join-Path $Prefix 'frontend') -Recurse
  Copy-Item (Join-Path $unpack 'env.example') (Join-Path $Conf 'env.example') -Force
  New-Item -ItemType Directory (Join-Path $Prefix 'frontend\dist\apps\frontend\cache') -Force | Out-Null

  # ------------------------------------------------------------- configuration
  if (-not (Test-Path $EnvFile)) {
    Say "Writing $EnvFile"
    $envText = @"
# Written by install.ps1. Every setting of env.example (next to this file) works here as well.
# After a change restart the tasks: Stop-ScheduledTask / Start-ScheduledTask work-backend, work-frontend
WORK_DATABASE_URL=$DatabaseUrl
WORK_JWT_SECRET=$(New-Secret 48)
WORK_ENCRYPTION_KEY=$(New-Secret 32)
WORK_FRONTEND_URL=$Url
WORK_BIND_ADDR=127.0.0.1:3001
WORK_UPLOAD_DIR=$(Join-Path $Data 'uploads')
WORK_BACKUP_DIR=$(Join-Path $Data 'backups')
WORK_TRUSTED_PROXY_HOPS=1
BACKEND_URL=http://127.0.0.1:3001
PORT=3000
HOSTNAME=127.0.0.1
NODE_ENV=production
NEXT_TELEMETRY_DISABLED=1
"@
    [IO.File]::WriteAllText($EnvFile, $envText.Replace("`r`n", "`n"))
  } else {
    Say "Keeping the existing $EnvFile"
  }
  [IO.File]::WriteAllText((Join-Path $Conf 'version.env'), "WORK_VERSION=$Version`n")

  # Secrets: only administrators, SYSTEM and the service account may read the configuration.
  icacls $Conf /inheritance:r /grant:r 'SYSTEM:(OI)(CI)F' 'Administrators:(OI)(CI)F' "${SvcUser}:(OI)(CI)M" | Out-Null
  icacls $Prefix /inheritance:r /grant:r 'SYSTEM:(OI)(CI)F' 'Administrators:(OI)(CI)F' "${SvcUser}:(OI)(CI)RX" | Out-Null
  icacls (Join-Path $Prefix 'frontend\dist\apps\frontend\cache') /grant:r "${SvcUser}:(OI)(CI)M" | Out-Null

  # ------------------------------------------------------------- the tasks
  Say 'Setting up the services'
  $wrapper = @'
param([string]$Exe, [string]$ArgLine, [string]$Dir)
# Loads work.env and version.env into this process, then runs the program and passes its exit code on.
foreach ($f in 'work.env', 'version.env') {
  Get-Content (Join-Path $PSScriptRoot $f) | Where-Object { $_ -match '^\s*[^#\s][^=]*=' } | ForEach-Object {
    $k, $v = $_ -split '=', 2
    [Environment]::SetEnvironmentVariable($k.Trim(), $v.Trim(), 'Process')
  }
}
$ArgList = if ($ArgLine) { $ArgLine -split '\|' } else { @() }
$env:XDG_DATA_HOME = Join-Path $PSScriptRoot 'data\caddy'
Set-Location $Dir
$log = Join-Path $PSScriptRoot ('data\logs\' + [IO.Path]::GetFileNameWithoutExtension($Exe) + '.log')
& $Exe @ArgList *>> $log
exit $LASTEXITCODE
'@
  # The wrapper lives next to the env files, so $PSScriptRoot finds them.
  Set-Content (Join-Path $Conf 'run.ps1') $wrapper -Encoding UTF8

  $svcCred = $null
  if ($script:svcPassNew) { $svcCred = $script:svcPassNew }
  else {
    # The account exists from an earlier run: give it a new password, it is only stored in the tasks.
    $svcCred = New-Secret 24 -Hex
    Set-LocalUser -Name $SvcUser -Password (ConvertTo-SecureString $svcCred -AsPlainText -Force)
  }

  function Register-WorkTask($name, $exe, $argList, $dir) {
    $psArgs = "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $Conf 'run.ps1')`" -Exe `"$exe`" -Dir `"$dir`""
    if ($argList) { $psArgs += " -ArgLine `"$($argList -join '|')`"" }
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $psArgs
    $trigger = New-ScheduledTaskTrigger -AtStartup
    $settings = New-ScheduledTaskSettingsSet -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
    Register-ScheduledTask -TaskName $name -Action $action -Trigger $trigger -Settings $settings -User $SvcUser -Password $svcCred -RunLevel Limited -Force | Out-Null
    Start-ScheduledTask -TaskName $name
  }
  Register-WorkTask 'work-backend' (Join-Path $Prefix 'bin\work-backend.exe') @() $Prefix
  Register-WorkTask 'work-frontend' $nodeExe @('apps/frontend/server.js') (Join-Path $Prefix 'frontend')

  # ------------------------------------------------------------- HTTPS (optional)
  if ($Domain) {
    Say "Setting up Caddy for https://$Domain"
    if (-not (Get-Command caddy -ErrorAction SilentlyContinue)) {
      if (Get-Command winget -ErrorAction SilentlyContinue) { winget install --id CaddyServer.Caddy --silent --accept-package-agreements --accept-source-agreements }
      elseif (Get-Command choco -ErrorAction SilentlyContinue) { choco install caddy -y }
      else { Die 'Install Caddy (https://caddyserver.com/download) and run this again.' }
      $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    }
    $caddy = (Get-Command caddy).Source
    New-Item -ItemType Directory (Join-Path $Data 'caddy') -Force | Out-Null
    icacls (Join-Path $Data 'caddy') /grant:r "${SvcUser}:(OI)(CI)M" | Out-Null
    icacls (Split-Path $caddy) /grant "${SvcUser}:(OI)(CI)RX" | Out-Null
    Set-Content (Join-Path $Conf 'Caddyfile') "$Domain {`n    reverse_proxy 127.0.0.1:3000`n}`n" -Encoding ASCII
    Register-WorkTask 'work-caddy' $caddy @('run', '--config', (Join-Path $Conf 'Caddyfile'), '--adapter', 'caddyfile') $Conf
    if (-not (Get-NetFirewallRule -DisplayName 'work https' -ErrorAction SilentlyContinue)) {
      New-NetFirewallRule -DisplayName 'work https' -Direction Inbound -Protocol TCP -LocalPort 80, 443 -Action Allow | Out-Null
    }
  }

  Say 'Waiting for the app'
  $ok = $false
  for ($i = 0; $i -lt 40 -and -not $ok; $i++) {
    try { Invoke-WebRequest 'http://127.0.0.1:3000/api/v1/health' -UseBasicParsing -TimeoutSec 3 | Out-Null; $ok = $true } catch { Start-Sleep 2 }
  }
  if ($ok) {
    Write-Host "work $Version is running. Open $Url and register: the first account becomes the administrator." -ForegroundColor Green
  } else {
    Write-Host "The app did not answer yet. Logs: $(Join-Path $Data 'logs')" -ForegroundColor Yellow
    exit 1
  }
} finally {
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
