# Installs the built installer silently, starts the application and checks that
# it stays up, writes its log and moves a plain-text secret out of its settings.
# Meant for a throwaway machine such as a CI runner: it uses the real user folders.
param([Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference = 'Stop'

$data = Join-Path $env:APPDATA 'io.github.9erza.deckflux'
$log = Join-Path $env:LOCALAPPDATA 'io.github.9erza.deckflux\logs\deckflux.log'
if (Test-Path $data) { throw "DeckFlux settings exist already; refusing to overwrite them" }
New-Item -ItemType Directory $data | Out-Null
$config = @{
  version = 1; brightness = 60; active_profile = 'default'
  obs = @{ port = 4455; password = 'smoke-test-secret' }
  profiles = @{ default = @{ name = 'Default'; folders = @{ root = @{} } } }
}
$config | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $data 'config.json') -Encoding utf8NoBOM

Start-Process $Installer -ArgumentList '/S' -Wait
$exe = Join-Path $env:LOCALAPPDATA 'DeckFlux\deckflux.exe'
if (-not (Test-Path $exe)) { throw "not installed at $exe" }

$app = Start-Process $exe -ArgumentList '--hidden' -PassThru
Start-Sleep 10
if ($app.HasExited) { throw "exited with $($app.ExitCode)" }
# A second start shows the window of the first.
Start-Process $exe
Start-Sleep 10
if ($app.HasExited) { throw "exited after opening the window with $($app.ExitCode)" }

Get-Content $log
if (-not (Select-String -Path $log -Pattern 'started' -Quiet)) { throw 'no start in the log' }
if (Select-String -Path $log -Pattern 'panicked' -Quiet) { throw 'a panic in the log' }
if (Select-String -Path (Join-Path $data 'config.json') -Pattern 'smoke-test-secret' -Quiet) {
  throw 'the password is still in config.json'
}
Stop-Process -Id $app.Id
Write-Output 'smoke test passed'
