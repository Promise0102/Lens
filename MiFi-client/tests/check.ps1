param([switch]$Window,[switch]$Sms)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$client=Join-Path $root 'MiFi-client'
foreach ($script in 'navigation.js','snapshot.js'){
    & node.exe --check "$client\src\$script"
    if($LASTEXITCODE){throw "Syntax check failed for $script"}
}
& node.exe "$PSScriptRoot\inbox.cjs"
if($LASTEXITCODE){throw 'In-document inbox rendering tests failed.'}
if(!$Window){
    & "$client\build.ps1" -TestOnly
    return
}

# Never launch a production client. Build the isolated client with a separate
# instance name, simulated pipe and embedded read-only device responses.
& "$client\build.ps1" -Fixture
$native=Join-Path $root 'Lumedesktop-1.1.7\native-rebuild'
$case=Join-Path $env:TEMP ("lens-wifi-card-"+[guid]::NewGuid().ToString('N'))
$wifi=Join-Path $case 'WiFi'
$profile=Join-Path $case 'profile'
New-Item -ItemType Directory -Path $wifi,$profile -Force|Out-Null
Copy-Item -LiteralPath "$PSScriptRoot\bin\WiFi.exe" -Destination $wifi
Push-Location -LiteralPath $case
try{
    & cl.exe /nologo /std:c++20 /EHsc /utf-8 /MT /O1 /DNOMINMAX /DLUMADESK_SIMULATION "/I$native" /Fe:Lens.exe "$native\tests\mifi-card\feed_simulator.cpp" "$native\apps\shell\mifi_feed.cpp" advapi32.lib
    if($LASTEXITCODE){throw 'Reader build failed.'}
}finally{Pop-Location}

$old=@{}
$reader=$null
$child=$null
try{
    foreach($key in 'HOME','USERPROFILE','APPDATA','LOCALAPPDATA','TEMP','TMP','WEBVIEW2_USER_DATA_FOLDER'){
        $old[$key]=[Environment]::GetEnvironmentVariable($key,'Process')
        [Environment]::SetEnvironmentVariable($key,$profile,'Process')
    }
    $env:WEBVIEW2_USER_DATA_FOLDER="$wifi\SimulationProfile\Browser"
    $reader=Start-Process -FilePath "$case\Lens.exe" -WindowStyle Hidden -WorkingDirectory $case -RedirectStandardOutput "$case\receiver.txt" -PassThru
    Start-Sleep -Milliseconds 200
    # The desktop can also start a fresh client directly on the inbox.
    $entry=if($Sms){'--sms'}else{'--widget'}
    $child=Start-Process -FilePath "$wifi\WiFi.exe" -WindowStyle Hidden -WorkingDirectory $wifi -ArgumentList $entry,'--demo','--exercise-window' -PassThru
    if(!$reader.WaitForExit(32000) -or $reader.ExitCode -ne 0){throw 'Missing simulated card heartbeat or updated inbox.'}
    if(!$child.WaitForExit(9000) -or $child.ExitCode -ne 0){throw 'WiFi fixture did not exit after reader disconnect.'}
    $result=Get-Content -LiteralPath "$wifi\SimulationProfile\window-transition.txt" -Raw
    if(!$result.StartsWith('PASS')){throw 'Window transition failed.'}
    Get-Content -LiteralPath "$case\receiver.txt"
    Write-Output $result
}finally{
    foreach($key in $old.Keys){[Environment]::SetEnvironmentVariable($key,$old[$key],'Process')}
    foreach($process in $reader,$child){
        if($null -ne $process -and !$process.HasExited){$process.Kill()}
    }
}
