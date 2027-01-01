# Interoperate with a JVM phone on ephemeral IPv4 loopback sockets only.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-JVM-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($tmp)
$previous=$env:LENS_JVM_FIXTURE
try{
  & javac.exe -J-XX:-UsePerfData "-J-Djava.io.tmpdir=$tmp" "-J-Duser.home=$tmp" --release 11 -encoding UTF-8 -d $tmp "$PSScriptRoot\Phone.java"
  if($LASTEXITCODE){throw 'JVM build failed'}
  $env:LENS_JVM_FIXTURE=$tmp
  & cargo test --manifest-path "$root\rust\Cargo.toml" --target x86_64-pc-windows-msvc --locked --offline -p lumadrop tests::jvm_phone -- --ignored --exact
  if($LASTEXITCODE){throw 'JVM interop test failed'}
}finally{
  $env:LENS_JVM_FIXTURE=$previous
  $file=Join-Path $tmp 'Phone.class'
  if(Test-Path -LiteralPath $file){Remove-Item -LiteralPath $file}
  [IO.Directory]::Delete($tmp,$false)
}
