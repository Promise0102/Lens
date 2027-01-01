# Compile the product message loop and gesture handler against dummy ports.
# Runtime side effects are confined to a private test build folder.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
if(Test-Path -LiteralPath "$root\..\Lume-MiFi\toolchain\env.ps1"){. "$root\..\Lume-MiFi\toolchain\env.ps1"}
$src=[IO.File]::ReadAllText("$native\platform\windows\paste_history.cpp")
function Replace-PickerTestBody([string]$inputText,[string]$signature,[string]$body){
    $index=$inputText.IndexOf($signature,[StringComparison]::Ordinal)
    if($index -lt 0){throw "Missing $signature"}
    $begin=$inputText.IndexOf('{',$index)
    $end=$inputText.IndexOf("`n}",$begin,[StringComparison]::Ordinal)
    if($begin -lt 0 -or $end -lt $begin){throw "Missing body $signature"}
    return $inputText.Substring(0,$begin+1)+$body+$inputText.Substring($end)
}
$src=Replace-PickerTestBody $src 'bool CanDeliver(' 'return field!=nullptr;'
$src=Replace-PickerTestBody $src 'void InspectFocusedField(' 'field.password=fake::secret; field.id={fake::element};'
if($src -match 'GetFocusedElement|GetCurrentIsPassword'){throw 'Remaining UI Automation call'}
$out=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Paste-Worker-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $out -ItemType Directory)
[IO.File]::WriteAllText("$out\worker-port.inl",$src,[Text.UTF8Encoding]::new($false))
Push-Location -LiteralPath $out
try{
    # Only compile the production selection policy. Linking the desktop core
    # here would pull in real window APIs alongside the mocked worker.
    $policy="$root\rust\lens-core\src\paste.rs"
    & rustc.exe --edition 2024 --target x86_64-pc-windows-msvc --crate-name lens_paste --crate-type staticlib -C target-feature=+crt-static -C opt-level=2 -C panic=abort -o "$out\lens_paste.lib" $policy
    if($LASTEXITCODE){throw 'Paste model build failed'}
    $rust=@("$out\lens_paste.lib",'kernel32.lib','ntdll.lib','userenv.lib','ws2_32.lib','dbghelp.lib','synchronization.lib')
    foreach($fixture in 'keys','worker'){
        & cl.exe /nologo /W4 /WX /permissive- /EHsc /utf-8 /DWIN32 /D_WINDOWS /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 /std:c++17 /O1 /MT "/I$native" "/I$out" "/Fe:$fixture.exe" "$PSScriptRoot\$fixture.cpp" @rust /link /OPT:REF /SUBSYSTEM:CONSOLE
        if($LASTEXITCODE){throw "Paste $fixture fixture compile failed"}
        $imports=& dumpbin.exe /nologo /imports ".\$fixture.exe"
        if($LASTEXITCODE -or !$imports -or ($imports -match '(?i)user32\.dll|wtsapi32\.dll|ole32\.dll|uiautomationcore\.dll|Clipboard|SendInput|SetWindowsHookEx|RegisterHotKey|GetForegroundWindow|GetAsyncKeyState|OpenProcessToken')){throw "Unsafe import in $fixture fixture"}
        & ".\$fixture.exe"
        if($LASTEXITCODE){throw "Paste $fixture fixture failed"}
    }
}finally{
    Pop-Location
    foreach($name in 'lens_paste.lib','keys.exe','keys.obj','worker.exe','worker.obj','worker-port.inl'){
        $file=Join-Path $out $name
        if(Test-Path -LiteralPath $file){Remove-Item -LiteralPath $file}
    }
    [IO.Directory]::Delete($out,$false)
}
