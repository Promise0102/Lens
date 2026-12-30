param([Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9_-]+$')][string]$Label,[int]$Duration=19,[switch]$Warm,[switch]$ExerciseWindow)
$ErrorActionPreference='Stop'
$workspace=(Resolve-Path "$PSScriptRoot\..").Path
$case=Join-Path $PSScriptRoot "memory\$Label"
$wifi=Join-Path $case 'WiFi'
New-Item -ItemType Directory -Force -Path $wifi | Out-Null
if(!$Warm){
    Copy-Item -LiteralPath "$PSScriptRoot\Lens.exe" -Destination $case -Force
    Copy-Item -LiteralPath "$workspace\MiFi-client\tests\bin\WiFi.exe" -Destination $wifi -Force
}
# The named-pipe receiver and the dashboard must both be isolated fixture binaries.
$log=Join-Path $case 'receiver.txt'
$server=Start-Process -FilePath "$case\Lens.exe" -WorkingDirectory $case -WindowStyle Hidden -RedirectStandardOutput $log -PassThru
$client=$null
try {
  Start-Sleep -Milliseconds 300
  $arguments=@('--widget','--demo')
  if($ExerciseWindow){$arguments+='--exercise-window'}
  $client=Start-Process -FilePath "$wifi\WiFi.exe" -WorkingDirectory $wifi -WindowStyle Hidden -ArgumentList $arguments -PassThru
  $clock=[Diagnostics.Stopwatch]::StartNew()
  $samples=@()
  foreach($seconds in 3,8,12,16,19) {
    while($clock.Elapsed.TotalSeconds -lt $seconds){Start-Sleep -Milliseconds 100}
    $all=Get-CimInstance -ClassName Win32_Process -Property ProcessId,ParentProcessId,Name -Filter "Name='WiFi.exe' OR Name='msedgewebview2.exe'"
    $ids=@($client.Id)
    do{
      $fresh=@($all | Where-Object {($_.ParentProcessId -in $ids) -and ($_.ProcessId -notin $ids)} | ForEach-Object {$_.ProcessId})
      $ids+=$fresh
    }while($fresh.Count -gt 0)
    $mem=@(Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process -Property IDProcess,WorkingSetPrivate,PrivateBytes -Filter "Name LIKE 'msedgewebview2%' OR Name LIKE 'WiFi%'" | Where-Object {$_.IDProcess -in $ids})
    if(!$mem.Count){throw 'No fixture counters'}
    $x=[pscustomobject]@{sec=[math]::Round($clock.Elapsed.TotalSeconds,1); processes=$mem.Count;
       WSprivate=[math]::Round(($mem|Measure-Object WorkingSetPrivate -Sum).Sum/1MB,2);
       commit=[math]::Round(($mem|Measure-Object PrivateBytes -Sum).Sum/1MB,2);
       clientWS=[math]::Round(($mem|Where-Object IDProcess -eq $client.Id|Measure-Object WorkingSetPrivate -Sum).Sum/1MB,2)}
    $samples+=$x; Write-Output ($x|ConvertTo-Json -Compress)
  }
  $samples | ConvertTo-Json | Set-Content -LiteralPath "$case\samples.json" -Encoding utf8
  if(!$server.WaitForExit(15000) -or $server.ExitCode -ne 0){throw 'Fixture reader did not observe the new message'}
  Get-Content -LiteralPath $log -Tail 2
  if($ExerciseWindow){
    $transition=Get-Content -LiteralPath "$wifi\SimulationProfile\window-transition.txt" -Raw
    if(!$transition.StartsWith('PASS')){throw $transition}
    Write-Output $transition
  }
} finally {
  if(!$server.HasExited){$server.Kill()}
  if($client -and !$client.WaitForExit(9000)){$client.Kill()}
}

