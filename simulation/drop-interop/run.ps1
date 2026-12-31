$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
$drop=Join-Path $root 'LumaDrop'
$go=Join-Path $root 'toolchain\go-sdk\go\bin\go.exe'
if(!(Test-Path -LiteralPath $go)){$go=(Get-Command go.exe).Source}
$tmp=Join-Path $PSScriptRoot ('isolated-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($tmp)
Push-Location $tmp
try{
  Copy-Item -LiteralPath "$drop\go.mod","$drop\files_windows.go","$drop\credentials.go","$drop\hub.go","$drop\wire.go","$drop\main.go","$PSScriptRoot\Phone.java","$PSScriptRoot\jvm_test.go" -Destination $tmp
  $test=[IO.File]::ReadAllText("$drop\wire_test.go")
  $anchor='root, e := x509.ParseCertificate(caDER)'
  if(!$test.Contains($anchor)){throw 'Fixture helper changed'}
  $test=$test.Replace($anchor,'check(t, os.WriteFile(filepath.Join(dir,"fixture-ca.der"),caDER,0600)); '+$anchor)
  [IO.File]::WriteAllText("$tmp\wire_test.go",$test,[Text.UTF8Encoding]::new($false))
  & javac.exe --release 11 -encoding UTF-8 .\Phone.java
  if($LASTEXITCODE){throw 'JVM build failed'}
  & $go test -count=1 -v -timeout 38s -run '^Test(JVMPhone|LocalTransport|ForegroundFileSession|WaitingRecovery)$' .
  if($LASTEXITCODE){throw 'Interop test failed'}
}finally{
  Pop-Location
  foreach($file in 'go.mod','files_windows.go','credentials.go','hub.go','wire.go','main.go','Phone.java','jvm_test.go','wire_test.go','Phone.class'){
    $p=Join-Path $tmp $file
    if(Test-Path -LiteralPath $p){Remove-Item -LiteralPath $p}
  }
  [IO.Directory]::Delete($tmp,$false)
}
